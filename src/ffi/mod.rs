pub mod types;

use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::Path;
use std::sync::{Arc, Condvar, LazyLock, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;

use crate::presentation::{BASE_WEB_CSS, CARD_RUNTIME_JS, Presentation, WebCard, web_asset};
use crate::study::{StudySession, StudyView};
use crate::theme::Theme;

use types::{
    FfiBrowsePage, FfiCardInfo, FfiCardPayload, FfiDeckOptions, FfiDeckPreset, FfiEnvelope,
    FfiFilteredDeckCreated, FfiNoteDraft, FfiNoteTypeChoice, FfiRequest, FfiStatsSummary,
    FfiStudyView, FfiThemeState,
};

static BASE_WEB_CSS_CSTR: LazyLock<CString> =
    LazyLock::new(|| CString::new(BASE_WEB_CSS).expect("BASE_WEB_CSS contains no NUL bytes"));
static CARD_RUNTIME_JS_CSTR: LazyLock<CString> = LazyLock::new(|| {
    CString::new(CARD_RUNTIME_JS).expect("CARD_RUNTIME_JS contains no NUL bytes")
});

struct FfiJob {
    request: FfiRequest,
    reply: mpsc::Sender<Result<Value>>,
}

#[derive(Default)]
struct JobQueues {
    fast: VecDeque<FfiJob>,
    slow: VecDeque<FfiJob>,
    closed: bool,
}

struct PriorityInbox {
    queues: Mutex<JobQueues>,
    wake: Condvar,
}

impl PriorityInbox {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            queues: Mutex::new(JobQueues::default()),
            wake: Condvar::new(),
        })
    }

    fn push(&self, job: FfiJob, slow: bool) {
        let mut q = self.queues.lock().unwrap();
        if q.closed {
            let _ = job.reply.send(Err(anyhow::anyhow!("Session closed")));
            return;
        }
        if slow {
            q.slow.push_back(job);
        } else {
            q.fast.push_back(job);
        }
        self.wake.notify_one();
    }

    fn pop_or_prefetch(&self, session: &mut Option<StudySession>) -> Option<FfiJob> {
        let mut q = self.queues.lock().unwrap();
        loop {
            if let Some(job) = q.fast.pop_front().or_else(|| q.slow.pop_front()) {
                return Some(job);
            }
            if q.closed {
                return None;
            }
            if let Some(study) = session.as_mut() {
                drop(q);
                study.prefetch_next();
                q = self.queues.lock().unwrap();
                if let Some(job) = q.fast.pop_front().or_else(|| q.slow.pop_front()) {
                    return Some(job);
                }
                if q.closed {
                    return None;
                }
            }
            q = self.wake.wait(q).unwrap();
        }
    }
}

fn is_slow_request(request: &FfiRequest) -> bool {
    matches!(
        request,
        FfiRequest::Sync { .. }
            | FfiRequest::FullUpload { .. }
            | FfiRequest::FullDownload { .. }
            | FfiRequest::ImportApkg { .. }
            | FfiRequest::RestorePackage { .. }
            | FfiRequest::ExportApkg { .. }
            | FfiRequest::ExportColpkg { .. }
            | FfiRequest::ExportSelectedApkg { .. }
            | FfiRequest::OptimizeFsrs { .. }
            | FfiRequest::CheckDatabase
            | FfiRequest::CreateBackup { .. }
    )
}

struct FfiWorker {
    inbox: Arc<PriorityInbox>,
    thread: Option<JoinHandle<()>>,
}

impl FfiWorker {
    fn start() -> Result<Self> {
        let inbox = PriorityInbox::new();
        let worker_inbox = inbox.clone();
        let thread = thread::Builder::new()
            .name("tempo-ffi-collection".into())
            .spawn(move || {
                let mut session: Option<StudySession> = None;
                let mut active_web_card: Option<WebCard> = None;
                while let Some(job) = worker_inbox.pop_or_prefetch(&mut session) {
                    let outcome = dispatch_request(
                        &mut session,
                        &mut active_web_card,
                        job.request,
                    );
                    let _ = job.reply.send(outcome);
                }
            })
            .context("Start Tempo FFI worker thread")?;

        Ok(Self {
            inbox,
            thread: Some(thread),
        })
    }

    fn call(&self, request: FfiRequest) -> Result<Value> {
        let slow = is_slow_request(&request);
        let (tx, rx) = mpsc::channel();
        self.inbox.push(FfiJob { request, reply: tx }, slow);
        rx.recv().context("Tempo FFI worker stopped unexpectedly")?
    }
}

impl Drop for FfiWorker {
    fn drop(&mut self) {
        if let Ok(mut q) = self.inbox.queues.lock() {
            q.closed = true;
            self.inbox.wake.notify_all();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn active_session(session: &mut Option<StudySession>) -> Result<&mut StudySession> {
    session
        .as_mut()
        .context("No collection is currently open.")
}

fn capture_view(
    view: StudyView,
    active_web_card: &mut Option<WebCard>,
) -> Result<Value> {
    *active_web_card = view.card.as_ref().and_then(|card| match &card.presentation {
        Presentation::Web(web) => Some(WebCard {
            front: web.front.clone(),
            back: web.back.clone(),
            css: web.css.clone(),
            template_number: web.template_number,
            has_typing: web.has_typing,
            front_sounds: web.front_sounds.clone(),
            back_sounds: web.back_sounds.clone(),
            front_tts: web.front_tts.clone(),
            back_tts: web.back_tts.clone(),
            has_hints: web.has_hints,
        }),
        Presentation::Native(_) => None,
    });
    to_value(FfiStudyView::from(&view))
}

fn to_value<T: Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value).context("Serialize FFI response")
}

fn dispatch_request(
    session: &mut Option<StudySession>,
    active_web_card: &mut Option<WebCard>,
    request: FfiRequest,
) -> Result<Value> {
    match request {
        FfiRequest::Open { path, create, demo } => {
            let mut opened = StudySession::open(Path::new(&path), create, demo)?;
            let view = opened.refresh()?;
            *session = Some(opened);
            capture_view(view, active_web_card)
        }
        FfiRequest::OpenWithMediaPaths {
            path,
            media_folder,
            media_db,
            create,
        } => {
            let mut opened = StudySession::open_with_media_paths(
                Path::new(&path),
                Path::new(&media_folder),
                Path::new(&media_db),
                create,
            )?;
            let view = opened.refresh()?;
            *session = Some(opened);
            capture_view(view, active_web_card)
        }
        FfiRequest::RestorePackage {
            package_path,
            parent_dir,
        } => {
            let mut restored =
                StudySession::restore_package(Path::new(&package_path), Path::new(&parent_dir))?;
            let view = restored.refresh()?;
            *session = Some(restored);
            capture_view(view, active_web_card)
        }
        FfiRequest::Refresh => {
            let view = active_session(session)?.refresh()?;
            capture_view(view, active_web_card)
        }
        FfiRequest::SelectDeck { id } => {
            let view = active_session(session)?.select(id)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::Grade {
            ticket,
            rating,
            milliseconds,
        } => {
            let view = active_session(session)?.grade(ticket, rating.into(), milliseconds)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::CompareAnswer { ticket, input } => {
            let html = active_session(session)?.compare(ticket, input)?;
            to_value(html)
        }
        FfiRequest::Undo => {
            let view = active_session(session)?.undo()?;
            capture_view(view, active_web_card)
        }
        FfiRequest::Redo => {
            let view = active_session(session)?.redo()?;
            capture_view(view, active_web_card)
        }
        FfiRequest::ImportApkg { path } => {
            let view = active_session(session)?.import(Path::new(&path))?;
            capture_view(view, active_web_card)
        }
        FfiRequest::ExportApkg {
            path,
            query,
            include_scheduling,
            include_media,
            include_deck_configs,
        } => {
            active_session(session)?.export_apkg(
                Path::new(&path),
                &query,
                include_scheduling,
                include_media,
                include_deck_configs,
            )?;
            to_value(())
        }
        FfiRequest::ExportColpkg {
            path,
            with_media,
            legacy,
        } => {
            active_session(session)?.export_colpkg(Path::new(&path), with_media, legacy)?;
            to_value(())
        }
        FfiRequest::ExportSelectedApkg {
            path,
            card_ids,
            include_scheduling,
            include_media,
            include_deck_configs,
        } => {
            active_session(session)?.export_selected_apkg(
                Path::new(&path),
                &card_ids,
                include_scheduling,
                include_media,
                include_deck_configs,
            )?;
            to_value(())
        }
        FfiRequest::Sync {
            credentials,
            include_media,
        } => {
            let creds = credentials.map(|c| (c.username, c.password));
            let view = active_session(session)?.sync(creds, include_media)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::FullUpload { include_media } => {
            let view = active_session(session)?.full_upload(include_media)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::FullDownload { include_media } => {
            let view = active_session(session)?.full_download(include_media)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::IsSignedIn => {
            let signed_in = active_session(session)?.is_signed_in();
            to_value(signed_in)
        }
        FfiRequest::LogoutSync => {
            active_session(session)?.logout_sync()?;
            to_value(())
        }
        FfiRequest::Browse {
            query,
            mode,
            sort,
            reverse,
            offset,
        } => {
            let page = active_session(session)?.browse_sorted(
                &query,
                mode.into(),
                sort.to_sort_mode(reverse),
                offset,
            )?;
            to_value(FfiBrowsePage::from(page))
        }
        FfiRequest::CardInfo { card_id } => {
            let info = active_session(session)?.card_info(card_id)?;
            to_value(FfiCardInfo::from(info))
        }
        FfiRequest::NoteTypes => {
            let types: Vec<FfiNoteTypeChoice> = active_session(session)?
                .note_types()?
                .into_iter()
                .map(FfiNoteTypeChoice::from)
                .collect();
            to_value(types)
        }
        FfiRequest::NoteDraft { id } => {
            let draft = active_session(session)?.note_draft(id)?;
            to_value(FfiNoteDraft::from(draft))
        }
        FfiRequest::CreateNote {
            notetype_id,
            deck_id,
            fields,
            tags,
        } => {
            let view = active_session(session)?.create_note(deck_id, notetype_id, fields, tags)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::EditNote {
            note_id,
            notetype_id,
            fields,
            tags,
        } => {
            let view = active_session(session)?.edit_note(note_id, notetype_id, fields, tags)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::CreateDeck { name } => {
            let view = active_session(session)?.create_deck(&name)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::RenameDeck { id, name } => {
            let view = active_session(session)?.rename_deck(id, &name)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::DeleteDeck { id } => {
            let view = active_session(session)?.delete_deck(id)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::GetDeckDescription { id } => {
            let desc = active_session(session)?.get_deck_description(id)?;
            to_value(desc)
        }
        FfiRequest::SetDeckDescription { id, description } => {
            let view = active_session(session)?.set_deck_description(id, &description)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::GetDeckConfig { deck_id } => {
            let cfg = active_session(session)?.get_deck_config(deck_id)?;
            to_value(FfiDeckOptions::from(cfg))
        }
        FfiRequest::UpdateDeckConfig { deck_id, options } => {
            let view = active_session(session)?.update_deck_config(deck_id, options.into())?;
            capture_view(view, active_web_card)
        }
        FfiRequest::OptimizeFsrs { deck_id } => {
            let params = active_session(session)?.optimize_fsrs(deck_id)?;
            to_value(params)
        }
        FfiRequest::ListPresets => {
            let presets: Vec<FfiDeckPreset> = active_session(session)?
                .list_presets()?
                .into_iter()
                .map(FfiDeckPreset::from)
                .collect();
            to_value(presets)
        }
        FfiRequest::CreatePreset {
            name,
            clone_from_id,
        } => {
            let preset = active_session(session)?.create_preset(&name, clone_from_id)?;
            to_value(FfiDeckPreset::from(preset))
        }
        FfiRequest::RenamePreset { preset_id, name } => {
            active_session(session)?.rename_preset(preset_id, &name)?;
            to_value(())
        }
        FfiRequest::DeletePreset { preset_id } => {
            active_session(session)?.delete_preset(preset_id)?;
            to_value(())
        }
        FfiRequest::AssignPreset { deck_id, preset_id } => {
            let view = active_session(session)?.assign_preset(deck_id, preset_id)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::CreateFilteredDeck { config } => {
            let (deck_id, view) = active_session(session)?.create_filtered_deck(config.into())?;
            let study_view = FfiStudyView::from(&view);
            let _ = capture_view(view, active_web_card)?;
            to_value(FfiFilteredDeckCreated {
                deck_id,
                view: study_view,
            })
        }
        FfiRequest::UpdateFilteredDeck { deck_id, config } => {
            let view = active_session(session)?.update_filtered_deck(deck_id, config.into())?;
            capture_view(view, active_web_card)
        }
        FfiRequest::RebuildFilteredDeck { deck_id } => {
            let view = active_session(session)?.rebuild_filtered_deck(deck_id)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::EmptyFilteredDeck { deck_id } => {
            let view = active_session(session)?.empty_filtered_deck(deck_id)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::CustomStudy { deck_id, preset } => {
            let view = active_session(session)?.custom_study(deck_id, preset.into())?;
            capture_view(view, active_web_card)
        }
        FfiRequest::BuryCards { card_ids } => {
            let view = active_session(session)?.bury_cards(&card_ids)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::BuryNotes { note_ids } => {
            let view = active_session(session)?.bury_notes(&note_ids)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::SuspendCards { card_ids } => {
            let view = active_session(session)?.suspend_cards(&card_ids)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::SuspendNotes { note_ids } => {
            let view = active_session(session)?.suspend_notes(&note_ids)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::UnsuspendCards { card_ids } => {
            let view = active_session(session)?.unsuspend_cards(&card_ids)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::SetUserFlag { card_ids, flag } => {
            let view = active_session(session)?.set_user_flag(&card_ids, flag)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::ToggleMark { note_ids } => {
            let view = active_session(session)?.toggle_mark(&note_ids)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::RemoveNotes { note_ids } => {
            let view = active_session(session)?.remove_notes(&note_ids)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::SetDeck { card_ids, deck_id } => {
            let view = active_session(session)?.set_deck(&card_ids, deck_id)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::ForgetCards {
            card_ids,
            restore_original_position,
            reset_counts,
        } => {
            let view = active_session(session)?.forget_cards(
                &card_ids,
                restore_original_position,
                reset_counts,
            )?;
            capture_view(view, active_web_card)
        }
        FfiRequest::SetDueDate { card_ids, days } => {
            let view = active_session(session)?.set_due_date(&card_ids, &days)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::AddTags { note_ids, tags } => {
            let view = active_session(session)?.add_tags(&note_ids, &tags)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::RemoveTags { note_ids, tags } => {
            let view = active_session(session)?.remove_tags(&note_ids, &tags)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::RepositionCards {
            card_ids,
            start,
            step,
            randomize,
            shift_existing,
        } => {
            let view = active_session(session)?.reposition_cards(
                &card_ids,
                start,
                step,
                randomize,
                shift_existing,
            )?;
            capture_view(view, active_web_card)
        }
        FfiRequest::FindAndReplace {
            note_ids,
            search,
            replace,
            field,
        } => {
            let view =
                active_session(session)?.find_and_replace(&note_ids, &search, &replace, field)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::ChangeNotetypeBulk {
            note_ids,
            new_notetype_id,
        } => {
            let view =
                active_session(session)?.change_notetype_bulk(&note_ids, new_notetype_id)?;
            capture_view(view, active_web_card)
        }
        FfiRequest::AllTags => {
            let tags = active_session(session)?.all_tags()?;
            to_value(tags)
        }
        FfiRequest::StatsSummary { query, days } => {
            let summary = active_session(session)?.stats_summary(&query, days)?;
            to_value(FfiStatsSummary::from(summary))
        }
        FfiRequest::StudiedToday => {
            let text = active_session(session)?.studied_today()?;
            to_value(text)
        }
        FfiRequest::CheckDatabase => {
            let problems = active_session(session)?.check_database()?;
            to_value(problems)
        }
        FfiRequest::CreateBackup {
            backup_folder,
            force,
        } => {
            let created =
                active_session(session)?.create_backup(Path::new(&backup_folder), force)?;
            to_value(created)
        }
        FfiRequest::AddMediaFile { path } => {
            let filename = active_session(session)?.add_media_file(Path::new(&path))?;
            to_value(filename)
        }
        FfiRequest::UnusedMedia => {
            let files = active_session(session)?.unused_media()?;
            to_value(files)
        }
        FfiRequest::TrashMedia { files } => {
            active_session(session)?.trash_media(&files)?;
            to_value(())
        }
        FfiRequest::WebPayload {
            answer,
            comparison,
            dark,
        } => {
            let web = active_web_card
                .as_ref()
                .context("No active WebCard is loaded.")?;
            let payload = web.payload_with_appearance(answer, comparison.as_deref(), dark);
            to_value(FfiCardPayload::from(payload))
        }
        FfiRequest::ThemeLoad { folder } => {
            let (theme, palette) = Theme::load(Path::new(&folder));
            to_value(FfiThemeState { theme, palette })
        }
        FfiRequest::ThemeApply { theme, folder } => {
            let palette = theme.apply(Path::new(&folder))?;
            to_value(FfiThemeState { theme, palette })
        }
    }
}

pub struct TempoSessionHandle {
    worker: FfiWorker,
}

fn envelope_cstring(result: Result<Value>) -> *mut c_char {
    let envelope = match result {
        Ok(value) => FfiEnvelope::Ok(value),
        Err(err) => FfiEnvelope::Err(format!("{err:#}")),
    };
    let json = serde_json::to_string(&envelope)
        .unwrap_or_else(|_| r#"{"err":"Failed to serialize FFI response"}"#.to_string());
    let sanitized = json.replace('\0', "");
    CString::new(sanitized)
        .expect("NUL bytes removed")
        .into_raw()
}

#[unsafe(no_mangle)]
pub extern "C" fn tempo_session_create() -> *mut TempoSessionHandle {
    let created = std::panic::catch_unwind(|| match FfiWorker::start() {
        Ok(worker) => Box::into_raw(Box::new(TempoSessionHandle { worker })),
        Err(_) => std::ptr::null_mut(),
    });
    created.unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn tempo_session_destroy(handle: *mut TempoSessionHandle) {
    if handle.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(handle));
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn tempo_session_call(
    handle: *mut TempoSessionHandle,
    request_json: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if handle.is_null() {
            return envelope_cstring(Err(anyhow::anyhow!("Null TempoSessionHandle")));
        }
        if request_json.is_null() {
            return envelope_cstring(Err(anyhow::anyhow!("Null request_json")));
        }
        let c_str = unsafe { CStr::from_ptr(request_json) };
        let parsed = match c_str.to_str() {
            Ok(s) => serde_json::from_str::<FfiRequest>(s).context("Invalid request JSON"),
            Err(e) => Err(anyhow::anyhow!("Invalid UTF-8 in request_json: {e}")),
        };
        match parsed {
            Ok(req) => {
                let session = unsafe { &*handle };
                envelope_cstring(session.worker.call(req))
            }
            Err(err) => envelope_cstring(Err(err)),
        }
    }));

    result.unwrap_or_else(|_| {
        envelope_cstring(Err(anyhow::anyhow!("Panic inside tempo_session_call")))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn tempo_web_asset(path: *const c_char, out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        unsafe { *out_len = 0 };
    }
    if path.is_null() {
        return std::ptr::null();
    }
    let Ok(path_str) = (unsafe { CStr::from_ptr(path) }).to_str() else {
        return std::ptr::null();
    };
    if let Some(bytes) = web_asset(path_str) {
        if !out_len.is_null() {
            unsafe { *out_len = bytes.len() };
        }
        bytes.as_ptr()
    } else {
        std::ptr::null()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn tempo_base_web_css() -> *const c_char {
    BASE_WEB_CSS_CSTR.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn tempo_card_runtime_js() -> *const c_char {
    CARD_RUNTIME_JS_CSTR.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn tempo_string_free(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(ptr));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    unsafe fn call_json(handle: *mut TempoSessionHandle, req: Value) -> Value {
        let req_str = CString::new(req.to_string()).unwrap();
        let raw = tempo_session_call(handle, req_str.as_ptr());
        assert!(!raw.is_null());
        let resp_str = unsafe { CStr::from_ptr(raw) }.to_str().unwrap().to_string();
        tempo_string_free(raw);
        serde_json::from_str(&resp_str).unwrap()
    }

    #[test]
    fn static_assets_and_null_safety() {
        tempo_string_free(std::ptr::null_mut());
        tempo_session_destroy(std::ptr::null_mut());

        let css = unsafe { CStr::from_ptr(tempo_base_web_css()) }
            .to_str()
            .unwrap();
        assert!(css.contains(".cloze"));

        let js = unsafe { CStr::from_ptr(tempo_card_runtime_js()) }
            .to_str()
            .unwrap();
        assert!(js.contains("tempoAttachTypeans"));

        let mut len: usize = 0;
        let math_path = CString::new("/.tempo-mathjax.js").unwrap();
        let ptr = tempo_web_asset(math_path.as_ptr(), &mut len);
        assert!(!ptr.is_null());
        assert!(len > 1000);

        let unknown = CString::new("/.does-not-exist").unwrap();
        let ptr2 = tempo_web_asset(unknown.as_ptr(), &mut len);
        assert!(ptr2.is_null());
        assert_eq!(len, 0);
    }

    #[test]
    fn session_error_handling() {
        let raw = tempo_session_call(std::ptr::null_mut(), std::ptr::null());
        let resp: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(raw) }.to_str().unwrap(),
        )
        .unwrap();
        tempo_string_free(raw);
        assert!(resp.get("err").is_some());

        let handle = tempo_session_create();
        assert!(!handle.is_null());

        let bad_json = CString::new("{not valid json").unwrap();
        let raw_bad = tempo_session_call(handle, bad_json.as_ptr());
        let resp_bad: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(raw_bad) }.to_str().unwrap(),
        )
        .unwrap();
        tempo_string_free(raw_bad);
        assert!(resp_bad.get("err").is_some());

        let no_col = unsafe { call_json(handle, json!({"op": "refresh"})) };
        assert!(no_col.get("err").is_some());

        tempo_session_destroy(handle);
    }

    #[test]
    fn full_demo_study_browse_stats_and_theme_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let col_path = dir.path().join("collection.anki2");

        let handle = tempo_session_create();
        assert!(!handle.is_null());

        // Open demo collection
        let opened = unsafe {
            call_json(
                handle,
                json!({
                    "op": "open",
                    "path": col_path.to_string_lossy(),
                    "create": true,
                    "demo": true
                }),
            )
        };
        let view = opened.get("ok").expect("open should succeed");
        let decks = view["decks"].as_array().unwrap();
        assert!(!decks.is_empty());

        // Refresh
        let refreshed = unsafe { call_json(handle, json!({"op": "refresh"})) };
        assert!(refreshed.get("ok").is_some());

        // Grade first card if present, then undo & redo
        if let Some(card) = refreshed["ok"]["card"].as_object() {
            let ticket = card["ticket"].as_u64().unwrap();
            let graded = unsafe {
                call_json(
                    handle,
                    json!({
                        "op": "grade",
                        "ticket": ticket,
                        "rating": "good",
                        "milliseconds": 1500
                    }),
                )
            };
            assert!(graded.get("ok").is_some());
            assert_eq!(graded["ok"]["can_undo"], true);

            let undone = unsafe { call_json(handle, json!({"op": "undo"})) };
            assert!(undone.get("ok").is_some());

            let redone = unsafe { call_json(handle, json!({"op": "redo"})) };
            assert!(redone.get("ok").is_some());
        }

        // Create deck, rename, delete
        let created_deck = unsafe {
            call_json(handle, json!({"op": "create_deck", "name": "FFI Test Deck"}))
        };
        let new_deck_id = created_deck["ok"]["decks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["name"] == "FFI Test Deck")
            .unwrap()["id"]
            .as_i64()
            .unwrap();

        let renamed = unsafe {
            call_json(
                handle,
                json!({"op": "rename_deck", "id": new_deck_id, "name": "FFI Renamed"}),
            )
        };
        assert!(renamed.get("ok").is_some());
        let renamed_deck_id = renamed["ok"]["decks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["name"] == "FFI Renamed")
            .unwrap()["id"]
            .as_i64()
            .unwrap();

        // Note types & create note
        let nts = unsafe { call_json(handle, json!({"op": "note_types"})) };
        let first_nt = nts["ok"]
            .as_array()
            .unwrap()
            .iter()
            .find(|nt| nt["name"] == "Basic")
            .unwrap_or_else(|| &nts["ok"].as_array().unwrap()[0]);
        let nt_id = first_nt["id"].as_i64().unwrap();
        let field_count = first_nt["fields"].as_array().unwrap().len();
        let mut fields = vec![String::from("Front FFI"); field_count];
        if field_count > 1 {
            fields[1] = String::from("Back FFI");
        }
        let created_note = unsafe {
            call_json(
                handle,
                json!({
                    "op": "create_note",
                    "notetype_id": nt_id,
                    "deck_id": renamed_deck_id,
                    "fields": fields,
                    "tags": "ffi_tag"
                }),
            )
        };
        assert!(created_note.get("ok").is_some(), "create_note failed: {created_note} (nt={first_nt})");

        // Browse & CardInfo
        let browsed = unsafe {
            call_json(
                handle,
                json!({
                    "op": "browse",
                    "query": "tag:ffi_tag",
                    "mode": "cards",
                    "sort": "sort_field",
                    "reverse": false,
                    "offset": 0
                }),
            )
        };
        let rows = browsed["ok"]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let card_id = rows[0]["key"].as_i64().unwrap();

        let info = unsafe { call_json(handle, json!({"op": "card_info", "card_id": card_id})) };
        assert_eq!(info["ok"]["card_id"], card_id);

        // Stats & CheckDatabase
        let stats = unsafe {
            call_json(handle, json!({"op": "stats_summary", "query": "", "days": 30}))
        };
        assert!(stats.get("ok").is_some());

        let db_check = unsafe { call_json(handle, json!({"op": "check_database"})) };
        assert!(db_check["ok"].is_array());

        // Delete test deck
        let deleted = unsafe { call_json(handle, json!({"op": "delete_deck", "id": renamed_deck_id})) };
        assert!(deleted.get("ok").is_some());

        // Theme apply & load
        let theme_dir = dir.path().join("theme");
        let applied = unsafe {
            call_json(
                handle,
                json!({
                    "op": "theme_apply",
                    "theme": "dark",
                    "folder": theme_dir.to_string_lossy()
                }),
            )
        };
        assert_eq!(applied["ok"]["theme"], "dark");
        assert_eq!(applied["ok"]["palette"]["dark"], true);

        let loaded = unsafe {
            call_json(
                handle,
                json!({
                    "op": "theme_load",
                    "folder": theme_dir.to_string_lossy()
                }),
            )
        };
        assert_eq!(loaded["ok"]["theme"], "dark");

        tempo_session_destroy(handle);
    }
}
