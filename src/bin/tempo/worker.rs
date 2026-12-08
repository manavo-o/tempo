use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use anyhow::{Context, Result};
use futures_channel::oneshot;
use tempo_review::mcp::{McpOutcome, handle_json_rpc};
use tempo_review::study::{
    CustomStudyPreset, DeckOptions, FilteredDeckConfig, Rating, StudySession, StudyView,
};

pub enum Request {
    Open(PathBuf, bool, bool),
    Import(PathBuf),
    Restore(PathBuf),
    Select(i64),
    Grade(u64, Rating, u32),
    Undo,
    Redo,
    Refresh,
    Sync(Option<(String, String)>, bool),
    FullUpload(bool),
    FullDownload(bool),
    CreateDeck(String),
    RenameDeck(i64, String),
    DeleteDeck(i64),
    SetDeckDescription(i64, String),
    UpdateDeckConfig(i64, DeckOptions),
    AssignPreset(i64, i64),
    CreateFilteredDeck(FilteredDeckConfig),
    UpdateFilteredDeck(i64, FilteredDeckConfig),
    RebuildFilteredDeck(i64),
    EmptyFilteredDeck(i64),
    AddNote(i64, i64, Vec<String>, String),
    EditNote(i64, i64, Vec<String>, String),
    BuryCards(Vec<i64>),
    BuryNotes(Vec<i64>),
    SuspendCards(Vec<i64>),
    SuspendNotes(Vec<i64>),
    UnsuspendCards(Vec<i64>),
    SetUserFlag(Vec<i64>, u32),
    ToggleMark(Vec<i64>),
    RemoveNotes(Vec<i64>),
    SetDeck(Vec<i64>, i64),
    ForgetCards(Vec<i64>, bool),
    SetDueDate(Vec<i64>, String),
    #[allow(dead_code)]
    CustomStudy(i64, CustomStudyPreset),
    #[allow(dead_code)]
    AddTags(Vec<i64>, String),
    #[allow(dead_code)]
    RemoveTags(Vec<i64>, String),
    #[allow(dead_code)]
    RepositionCards(Vec<i64>, u32, u32, bool, bool),
    #[allow(dead_code)]
    FindAndReplace(Vec<i64>, String, String, Option<String>),
    #[allow(dead_code)]
    ChangeNotetypeBulk(Vec<i64>, i64),
}

type CollectionJob = Box<dyn FnOnce(Option<&mut StudySession>) + Send>;

enum Job {
    Study(Request, oneshot::Sender<Result<StudyView>>),
    Read(CollectionJob),
    Mcp {
        request: String,
        reply: oneshot::Sender<McpOutcome>,
    },
}

#[derive(Default)]
struct JobQueues {
    fast: VecDeque<Job>,
    slow: VecDeque<Job>,
    closed: bool,
}

type McpNotifier = Arc<dyn Fn() + Send + Sync>;

struct PriorityInbox {
    queues: Mutex<JobQueues>,
    wake: Condvar,
    mcp_notify: Mutex<Option<McpNotifier>>,
}

impl PriorityInbox {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            queues: Mutex::new(JobQueues::default()),
            wake: Condvar::new(),
            mcp_notify: Mutex::new(None),
        })
    }

    fn set_mcp_notifier(&self, cb: McpNotifier) {
        if let Ok(mut guard) = self.mcp_notify.lock() {
            *guard = Some(cb);
        }
    }

    fn notify_mcp_mutation(&self) {
        let cb = self.mcp_notify.lock().ok().and_then(|g| g.clone());
        if let Some(cb) = cb {
            cb();
        }
    }

    fn push_fast(&self, job: Job) {
        let mut q = self.queues.lock().unwrap();
        q.fast.push_back(job);
        self.wake.notify_one();
    }

    fn push_slow(&self, job: Job) {
        let mut q = self.queues.lock().unwrap();
        q.slow.push_back(job);
        self.wake.notify_one();
    }

    fn pop_or_prefetch(&self, session: &mut Option<StudySession>) -> Option<Job> {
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

impl Drop for Worker {
    fn drop(&mut self) {
        let mut q = self.inbox.queues.lock().unwrap();
        q.closed = true;
        self.inbox.wake.notify_all();
    }
}

pub struct Worker {
    inbox: Arc<PriorityInbox>,
}

#[derive(Clone)]
pub struct WorkerHandle {
    inbox: Arc<PriorityInbox>,
}

impl WorkerHandle {
    pub fn mcp_request(&self, request: String) -> oneshot::Receiver<McpOutcome> {
        let (reply, result) = oneshot::channel();
        self.inbox.push_fast(Job::Mcp { request, reply });
        result
    }
}

fn is_slow_request(request: &Request) -> bool {
    matches!(
        request,
        Request::Sync(..)
            | Request::FullUpload(_)
            | Request::FullDownload(_)
            | Request::Import(_)
            | Request::Restore(_)
    )
}

impl Worker {
    pub fn start() -> Result<Self> {
        let inbox = PriorityInbox::new();
        let worker_inbox = inbox.clone();
        thread::Builder::new()
            .name("tempo-collection".into())
            .spawn(move || {
                let mut session: Option<StudySession> = None;
                while let Some(job) = worker_inbox.pop_or_prefetch(&mut session) {
                    let (request, reply) = match job {
                        Job::Study(request, reply) => (request, reply),
                        Job::Read(operation) => {
                            operation(session.as_mut());
                            continue;
                        }
                        Job::Mcp { request, reply } => {
                            let outcome = handle_json_rpc(session.as_mut(), &request);
                            if outcome.mutated {
                                worker_inbox.notify_mcp_mutation();
                            }
                            let _ = reply.send(outcome);
                            continue;
                        }
                    };
                    let result = match request {
                        Request::Open(path, create, seed) => (|| {
                            if let Some(active) = session.as_mut()
                                && path.canonicalize().ok().as_deref() == Some(active.path())
                            {
                                return active.refresh();
                            }
                            let mut collection = StudySession::open(&path, create, seed)?;
                            let view = collection.refresh()?;
                            session = Some(collection);
                            Ok(view)
                        })(),
                        Request::Restore(package) => (|| {
                            let support = crate::ui::support_directory()?;
                            let mut restored = StudySession::restore_package(
                                &package,
                                &support.join("Restored Collections"),
                            )?;
                            let mut view = restored.refresh()?;
                            view.message = Some(format!("Restored {}", restored.path().display()));
                            session = Some(restored);
                            Ok(view)
                        })(),
                        request => session
                            .as_mut()
                            .context("Open a collection first.")
                            .and_then(|study| match request {
                                Request::Select(deck) => study.select(deck),
                                Request::Grade(ticket, rating, elapsed) => {
                                    study.grade(ticket, rating, elapsed)
                                }
                                Request::Import(path) => study.import(&path),
                                Request::Undo => study.undo(),
                                Request::Redo => study.redo(),
                                Request::Refresh => study.refresh(),
                                Request::Sync(credentials, include_media) => {
                                    study.sync(credentials, include_media)
                                }
                                Request::FullUpload(include_media) => {
                                    study.full_upload(include_media)
                                }
                                Request::FullDownload(include_media) => {
                                    study.full_download(include_media)
                                }
                                Request::CreateDeck(name) => study.create_deck(&name),
                                Request::RenameDeck(id, name) => study.rename_deck(id, &name),
                                Request::DeleteDeck(id) => study.delete_deck(id),
                                Request::SetDeckDescription(id, desc) => {
                                    study.set_deck_description(id, &desc)
                                }
                                Request::UpdateDeckConfig(deck_id, options) => {
                                    study.update_deck_config(deck_id, options)
                                }
                                Request::AssignPreset(deck_id, preset_id) => {
                                    study.assign_preset(deck_id, preset_id)
                                }
                                Request::CreateFilteredDeck(cfg) => {
                                    study.create_filtered_deck(cfg).map(|(_, view)| view)
                                }
                                Request::UpdateFilteredDeck(deck_id, cfg) => {
                                    study.update_filtered_deck(deck_id, cfg)
                                }
                                Request::RebuildFilteredDeck(deck_id) => {
                                    study.rebuild_filtered_deck(deck_id)
                                }
                                Request::EmptyFilteredDeck(deck_id) => {
                                    study.empty_filtered_deck(deck_id)
                                }
                                Request::AddNote(deck, model, fields, tags) => {
                                    study.create_note(deck, model, fields, tags)
                                }
                                Request::EditNote(note, model, fields, tags) => {
                                    study.edit_note(note, model, fields, tags)
                                }
                                Request::BuryCards(ids) => study.bury_cards(&ids),
                                Request::BuryNotes(ids) => study.bury_notes(&ids),
                                Request::SuspendCards(ids) => study.suspend_cards(&ids),
                                Request::SuspendNotes(ids) => study.suspend_notes(&ids),
                                Request::UnsuspendCards(ids) => study.unsuspend_cards(&ids),
                                Request::SetUserFlag(ids, flag) => study.set_user_flag(&ids, flag),
                                Request::ToggleMark(ids) => study.toggle_mark(&ids),
                                Request::RemoveNotes(ids) => study.remove_notes(&ids),
                                Request::SetDeck(ids, deck_id) => study.set_deck(&ids, deck_id),
                                Request::ForgetCards(ids, reset_reps) => {
                                    study.forget_cards(&ids, true, reset_reps)
                                }
                                Request::SetDueDate(ids, days) => study.set_due_date(&ids, &days),
                                Request::CustomStudy(deck_id, preset) => {
                                    study.custom_study(deck_id, preset)
                                }
                                Request::AddTags(ids, tags) => study.add_tags(&ids, &tags),
                                Request::RemoveTags(ids, tags) => study.remove_tags(&ids, &tags),
                                Request::RepositionCards(ids, start, step, random, shift) => {
                                    study.reposition_cards(&ids, start, step, random, shift)
                                }
                                Request::FindAndReplace(ids, search, replace, field) => {
                                    study.find_and_replace(&ids, &search, &replace, field)
                                }
                                Request::ChangeNotetypeBulk(ids, nt) => {
                                    study.change_notetype_bulk(&ids, nt)
                                }
                                Request::Open(..) | Request::Restore(_) => unreachable!(),
                            }),
                    };
                    let _ = reply.send(result);
                }
            })?;
        Ok(Self { inbox })
    }

    pub fn compare(&self, ticket: u64, input: String) -> oneshot::Receiver<Result<String>> {
        self.query(move |session| session.compare(ticket, input))
    }

    pub fn query<T: Send + 'static>(
        &self,
        fn_on_worker: impl FnOnce(&mut StudySession) -> Result<T> + Send + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        let (reply, result) = oneshot::channel();
        self.inbox.push_fast(Job::Read(Box::new(move |session| {
            let response = session
                .context("Open a collection first.")
                .and_then(fn_on_worker);
            let _ = reply.send(response);
        })));
        result
    }

    #[allow(dead_code)]
    pub fn query_background<T: Send + 'static>(
        &self,
        fn_on_worker: impl FnOnce(&mut StudySession) -> Result<T> + Send + 'static,
    ) -> oneshot::Receiver<Result<T>> {
        let (reply, result) = oneshot::channel();
        self.inbox.push_slow(Job::Read(Box::new(move |session| {
            let response = session
                .context("Open a collection first.")
                .and_then(fn_on_worker);
            let _ = reply.send(response);
        })));
        result
    }

    pub fn handle(&self) -> WorkerHandle {
        WorkerHandle {
            inbox: self.inbox.clone(),
        }
    }

    pub fn set_mcp_notifier(&self, cb: impl Fn() + Send + Sync + 'static) {
        self.inbox.set_mcp_notifier(Arc::new(cb));
    }

    #[allow(dead_code)]
    pub fn mcp_request(&self, request: String) -> oneshot::Receiver<McpOutcome> {
        self.handle().mcp_request(request)
    }

    pub fn submit(&self, request: Request) -> oneshot::Receiver<Result<StudyView>> {
        let (reply, result) = oneshot::channel();
        let slow = is_slow_request(&request);
        let job = Job::Study(request, reply);
        if slow {
            self.inbox.push_slow(job);
        } else {
            self.inbox.push_fast(job);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn priority_inbox_runs_fast_jobs_before_slow_jobs() {
        let inbox = PriorityInbox::new();
        let (tx, rx) = mpsc::channel();
        let tx_slow = tx.clone();
        inbox.push_slow(Job::Read(Box::new(move |_| {
            let _ = tx_slow.send("slow");
        })));
        let tx_fast = tx;
        inbox.push_fast(Job::Read(Box::new(move |_| {
            let _ = tx_fast.send("fast");
        })));
        let mut session = None;
        for _ in 0..2 {
            if let Some(Job::Read(op)) = inbox.pop_or_prefetch(&mut session) {
                op(None);
            }
        }
        assert_eq!(rx.recv().unwrap(), "fast");
        assert_eq!(rx.recv().unwrap(), "slow");
    }
}
