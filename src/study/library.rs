use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use super::{StudySession, StudyView, save_sync_auth, sync_auth_path};
use anki::decks::{DeckKind, FilteredSearchTerm};
use anki::prelude::{CardId, DeckId, Note, NoteId, NotetypeId};
pub use anki::search::SortMode;
use anki::services::{DeckConfigService, DecksService, MediaService, SchedulerService};
use anki_proto::deck_config::UpdateDeckConfigsMode;
use anki_proto::decks::FilteredDeckForUpdate;
use anki_proto::media::{CheckMediaResponse, TrashMediaFilesRequest};
use anki_proto::scheduler::bury_or_suspend_cards_request::Mode as BuryOrSuspendMode;
use anki_proto::scheduler::{BuryOrSuspendCardsRequest, ComputeFsrsParamsRequest};
use anyhow::{Context, Result, ensure};

static SYNC_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static SYNC_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn sync_runtime() -> Result<&'static tokio::runtime::Runtime> {
    if let Some(rt) = SYNC_RUNTIME.get() {
        return Ok(rt);
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _ = SYNC_RUNTIME.set(rt);
    Ok(SYNC_RUNTIME.get().expect("runtime initialized"))
}

fn sync_client() -> Result<&'static reqwest::Client> {
    if let Some(client) = SYNC_CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()?;
    let _ = SYNC_CLIENT.set(client);
    Ok(SYNC_CLIENT.get().expect("client initialized"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrowseMode {
    Cards,
    Notes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrowseCardState {
    New,
    Learning,
    Review,
    Relearning,
}

impl BrowseCardState {
    fn from_card_type(ctype: i64) -> Self {
        match ctype {
            1 => Self::Learning,
            2 => Self::Review,
            3 => Self::Relearning,
            _ => Self::New,
        }
    }
}

enum BrowseIds {
    Cards(Vec<CardId>),
    Notes(Vec<NoteId>),
}

pub(super) struct BrowseIndex {
    query: String,
    mode: BrowseMode,
    sort: SortMode,
    ids: BrowseIds,
}

#[derive(Debug)]
pub struct BrowseRow {
    pub key: i64,
    pub note_id: i64,
    pub title: String,
    pub detail: String,
    pub deck_name: String,
    pub state: BrowseCardState,
    pub due: i64,
    pub interval: i32,
    pub flag: u8,
    pub suspended: bool,
    pub buried: bool,
    pub tags: String,
}

#[derive(Debug)]
pub struct BrowsePage {
    pub rows: Vec<BrowseRow>,
    pub total: usize,
    pub offset: usize,
}

impl BrowsePage {
    pub const SIZE: usize = 100;
}

#[derive(Clone, Debug)]
pub struct NoteTypeChoice {
    pub id: i64,
    pub name: String,
    pub fields: Vec<String>,
}

#[derive(Debug)]
pub struct NoteDraft {
    pub id: i64,
    pub model: NoteTypeChoice,
    pub fields: Vec<String>,
    pub tags: String,
}

#[derive(Clone, Debug)]
pub struct CardRevlogEntry {
    pub time: i64,
    pub review_kind: i32,
    pub button_chosen: u32,
    pub interval_secs: u64,
    pub last_interval_secs: u64,
    pub ease: u32,
    pub taken_secs: f32,
    pub stability: Option<f32>,
    pub difficulty: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct CardInfo {
    pub card_id: i64,
    pub note_id: i64,
    pub deck: String,
    pub original_deck: Option<String>,
    pub added: i64,
    pub first_review: Option<i64>,
    pub latest_review: Option<i64>,
    pub due_date: Option<i64>,
    pub due_position: Option<i32>,
    pub interval: u32,
    pub ease: u32,
    pub reviews: u32,
    pub lapses: u32,
    pub average_secs: f32,
    pub total_secs: f32,
    pub card_type: String,
    pub notetype: String,
    pub stability: Option<f32>,
    pub difficulty: Option<f32>,
    pub fsrs_retrievability: Option<f32>,
    pub fsrs_enabled: bool,
    pub desired_retention: Option<f32>,
    pub fsrs_params: Vec<f32>,
    pub preset: String,
    pub revlog: Vec<CardRevlogEntry>,
}

#[derive(Clone, Debug)]
pub struct DeckPreset {
    pub id: i64,
    pub name: String,
    pub use_count: u32,
}

#[derive(Clone, Debug)]
pub struct DeckOptions {
    pub preset_id: i64,
    pub preset_name: String,
    pub new_per_day: u32,
    pub reviews_per_day: u32,
    pub learn_steps: Vec<f32>,
    pub relearn_steps: Vec<f32>,
    pub fsrs_enabled: bool,
    pub desired_retention: f32,
    pub fsrs_params: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct FilteredDeckConfig {
    pub name: String,
    pub search: String,
    pub limit: u32,
    pub order: i32,
    pub reschedule: bool,
    pub second_search: Option<(String, u32, i32)>,
}

#[derive(Clone, Debug)]
pub struct StatsSummary {
    pub days: u32,
    pub studied_today_cards: u32,
    pub studied_today_secs: f32,
    pub card_counts_new: u32,
    pub card_counts_learning: u32,
    pub card_counts_young: u32,
    pub card_counts_mature: u32,
    pub card_counts_suspended: u32,
    pub card_counts_buried: u32,
    pub true_retention_young_passed: u32,
    pub true_retention_young_failed: u32,
    pub true_retention_mature_passed: u32,
    pub true_retention_mature_failed: u32,
    pub average_ease: f32,
    pub average_retrievability: f32,
    pub reviews_by_day: Vec<(i32, u32)>,
    pub intervals: Vec<(u32, u32)>,
    pub hourly_counts: Vec<(u32, u32)>,
    pub answer_buttons_learning: Vec<u32>,
    pub answer_buttons_young: Vec<u32>,
    pub answer_buttons_mature: Vec<u32>,
}

impl StudySession {
    pub fn is_signed_in(&self) -> bool {
        self.sync_auth.is_some()
    }

    pub fn logout_sync(&mut self) -> Result<()> {
        self.sync_auth = None;
        let path = sync_auth_path(&self.path);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    pub fn sync(
        &mut self,
        credentials: Option<(String, String)>,
        include_media: bool,
    ) -> Result<StudyView> {
        use anki::sync::collection::normal::SyncActionRequired;
        use anki::sync::login::sync_login;

        let runtime = sync_runtime()?;
        let client = sync_client()?;
        let mut auth = if let Some((username, password)) = credentials {
            runtime.block_on(sync_login(username, password, None, client.clone()))?
        } else {
            self.sync_auth
                .clone()
                .context("Sign in to AnkiWeb first.")?
        };

        let output = runtime.block_on(
            self.col_mut()
                .normal_sync(auth.clone(), client.clone()),
        )?;
        if let Some(endpoint) = output.new_endpoint {
            auth.endpoint = Some(endpoint.parse()?);
        }
        save_sync_auth(&sync_auth_path(&self.path), &auth)?;
        self.sync_auth = Some(auth.clone());

        let message = match output.required {
            SyncActionRequired::FullSyncRequired {
                upload_ok,
                download_ok,
            } => {
                let options = match (upload_ok, download_ok) {
                    (true, true) => "upload or download",
                    (true, false) => "upload only",
                    (false, true) => "download only",
                    (false, false) => "neither allowed",
                };
                format!(
                    "AnkiWeb requires a one-way full sync ({options}). Run full_upload or full_download."
                )
            }
            _ if include_media => {
                let media = self.col().media()?;
                let progress = self.col().new_progress_handler();
                match runtime.block_on(media.sync_media(progress, auth, client.clone(), None)) {
                    Ok(()) => "Collection and media synced.".into(),
                    Err(error) => format!("Collection synced. Media sync failed: {error}"),
                }
            }
            _ => "Collection synced.".into(),
        };
        self.browse_index = None;
        self.image_cache.clear();
        let mut view = self.refresh()?;
        view.message = Some(message);
        Ok(view)
    }

    pub fn full_upload(&mut self, include_media: bool) -> Result<StudyView> {
        self.full_sync(true, include_media)
    }

    pub fn full_download(&mut self, include_media: bool) -> Result<StudyView> {
        self.full_sync(false, include_media)
    }

    fn full_sync(&mut self, upload: bool, include_media: bool) -> Result<StudyView> {
        let auth = self
            .sync_auth
            .clone()
            .context("Sign in to AnkiWeb first.")?;
        let runtime = sync_runtime()?;
        let client = sync_client()?;
        let col = self
            .collection
            .take()
            .context("Collection is not currently open.")?;
        let res = if upload {
            runtime.block_on(col.full_upload(auth.clone(), client.clone()))
        } else {
            runtime.block_on(col.full_download(auth.clone(), client.clone()))
        };
        self.reopen_collection()?;
        res?;

        let message = if include_media {
            let media = self.col().media()?;
            let progress = self.col().new_progress_handler();
            match runtime.block_on(media.sync_media(progress, auth, client.clone(), None)) {
                Ok(()) => "Full sync and media sync completed.".into(),
                Err(error) => format!("Full sync completed. Media sync failed: {error}"),
            }
        } else {
            "Full sync completed.".into()
        };
        self.browse_index = None;
        self.image_cache.clear();
        let mut view = self.refresh()?;
        view.message = Some(message);
        Ok(view)
    }

    pub fn studied_today(&mut self) -> Result<String> {
        Ok(self.col_mut().studied_today()?)
    }

    pub fn stats(&mut self, query: &str) -> Result<anki_proto::stats::GraphsResponse> {
        self.stats_with_days(query, 30)
    }

    pub fn stats_with_days(
        &mut self,
        query: &str,
        days: u32,
    ) -> Result<anki_proto::stats::GraphsResponse> {
        use anki::services::StatsService;
        Ok(self.col_mut().graphs(anki_proto::stats::GraphsRequest {
            search: query.into(),
            days,
        })?)
    }

    pub fn stats_summary(&mut self, query: &str, days: u32) -> Result<StatsSummary> {
        let g = self.stats_with_days(query, days)?;
        let today = g.today.unwrap_or_default();
        let counts = g
            .card_counts
            .and_then(|c| c.excluding_inactive)
            .unwrap_or_default();
        let tr = g
            .true_retention
            .and_then(|t| t.all_time)
            .unwrap_or_default();
        let mut reviews_by_day: Vec<(i32, u32)> = g
            .reviews
            .map(|r| {
                r.count
                    .into_iter()
                    .map(|(d, v)| (d, v.learn + v.relearn + v.young + v.mature + v.filtered))
                    .collect()
            })
            .unwrap_or_default();
        reviews_by_day.sort_unstable_by_key(|(d, _)| *d);
        let mut intervals: Vec<(u32, u32)> = g
            .intervals
            .map(|i| i.intervals.into_iter().collect())
            .unwrap_or_default();
        intervals.sort_unstable_by_key(|(i, _)| *i);
        let hourly_counts: Vec<(u32, u32)> = g
            .hours
            .map(|h| {
                h.one_month
                    .into_iter()
                    .enumerate()
                    .map(|(hr, v)| (hr as u32, v.total))
                    .collect()
            })
            .unwrap_or_default();
        let ab = g
            .buttons
            .and_then(|b| b.one_month)
            .unwrap_or_default();
        Ok(StatsSummary {
            days,
            studied_today_cards: today.answer_count,
            studied_today_secs: today.answer_millis as f32 / 1000.0,
            card_counts_new: counts.new_cards,
            card_counts_learning: counts.learn + counts.relearn,
            card_counts_young: counts.young,
            card_counts_mature: counts.mature,
            card_counts_suspended: counts.suspended,
            card_counts_buried: counts.buried,
            true_retention_young_passed: tr.young_passed,
            true_retention_young_failed: tr.young_failed,
            true_retention_mature_passed: tr.mature_passed,
            true_retention_mature_failed: tr.mature_failed,
            average_ease: g.eases.map(|e| e.average).unwrap_or(0.0),
            average_retrievability: g.retrievability.map(|r| r.average).unwrap_or(0.0),
            reviews_by_day,
            intervals,
            hourly_counts,
            answer_buttons_learning: ab.learning,
            answer_buttons_young: ab.young,
            answer_buttons_mature: ab.mature,
        })
    }

    pub fn browse(
        &mut self,
        query: &str,
        mode: BrowseMode,
        requested_offset: usize,
    ) -> Result<BrowsePage> {
        self.browse_sorted(query, mode, SortMode::NoOrder, requested_offset)
    }

    pub fn browse_sorted(
        &mut self,
        query: &str,
        mode: BrowseMode,
        sort: SortMode,
        requested_offset: usize,
    ) -> Result<BrowsePage> {
        if !self
            .browse_index
            .as_ref()
            .is_some_and(|index| index.query == query && index.mode == mode && index.sort == sort)
        {
            let ids = match mode {
                BrowseMode::Cards => {
                    BrowseIds::Cards(self.col_mut().search_cards(query, sort.clone())?)
                }
                BrowseMode::Notes => {
                    BrowseIds::Notes(self.col_mut().search_notes(query, sort.clone())?)
                }
            };
            self.browse_index = Some(BrowseIndex {
                query: query.into(),
                mode,
                sort,
                ids,
            });
        }

        let deck_names: HashMap<i64, String> = self
            .col()
            .get_all_deck_names(false)?
            .into_iter()
            .map(|(id, name)| (id.0, name))
            .collect();

        let index = self
            .browse_index
            .as_ref()
            .expect("search index was populated");
        let mut rows = Vec::with_capacity(BrowsePage::SIZE);
        let (total, offset) = match &index.ids {
            BrowseIds::Cards(ids) => {
                let offset = page_offset(requested_offset, ids.len());
                let page_ids: Vec<i64> = ids
                    .iter()
                    .skip(offset)
                    .take(BrowsePage::SIZE)
                    .map(|id| id.0)
                    .collect();
                if !page_ids.is_empty() {
                    let ids_csv: String = page_ids
                        .iter()
                        .map(i64::to_string)
                        .collect::<Vec<_>>()
                        .join(",");
                    let sql = format!(
                        "SELECT c.id, c.nid, c.did, c.type, c.queue, c.due, c.ivl, c.flags, n.flds, n.tags \
                         FROM cards c JOIN notes n ON n.id = c.nid \
                         WHERE c.id IN ({ids_csv})"
                    );
                    let db = self.col().storage.db();
                    let mut stmt = db.prepare(&sql)?;
                    let mut map: HashMap<i64, BrowseRow> = HashMap::with_capacity(page_ids.len());
                    let mut query_rows = stmt.query([])?;
                    while let Some(r) = query_rows.next()? {
                        let cid: i64 = r.get(0)?;
                        let nid: i64 = r.get(1)?;
                        let did: i64 = r.get(2)?;
                        let ctype: i64 = r.get(3)?;
                        let queue: i64 = r.get(4)?;
                        let due: i64 = r.get(5)?;
                        let ivl: i32 = r.get(6)?;
                        let flags: i64 = r.get(7)?;
                        let flds: String = r.get(8)?;
                        let tags: String = r.get(9)?;
                        let first_field = flds.split('\x1f').next().unwrap_or_default();
                        let deck_name = deck_names.get(&did).cloned().unwrap_or_default();
                        let flag = (flags & 7) as u8;
                        let suspended = queue == -1;
                        let buried = queue == -2 || queue == -3;
                        map.insert(
                            cid,
                            BrowseRow {
                                key: cid,
                                note_id: nid,
                                title: clean_title(first_field),
                                detail: deck_name.clone(),
                                deck_name,
                                state: BrowseCardState::from_card_type(ctype),
                                due,
                                interval: ivl,
                                flag,
                                suspended,
                                buried,
                                tags: tags.trim().to_string(),
                            },
                        );
                    }
                    for cid in page_ids {
                        if let Some(row) = map.remove(&cid) {
                            rows.push(row);
                        }
                    }
                }
                (ids.len(), offset)
            }
            BrowseIds::Notes(ids) => {
                let offset = page_offset(requested_offset, ids.len());
                let page_ids: Vec<i64> = ids
                    .iter()
                    .skip(offset)
                    .take(BrowsePage::SIZE)
                    .map(|id| id.0)
                    .collect();
                if !page_ids.is_empty() {
                    let ids_csv: String = page_ids
                        .iter()
                        .map(i64::to_string)
                        .collect::<Vec<_>>()
                        .join(",");
                    let sql = format!(
                        "SELECT id, flds, tags FROM notes WHERE id IN ({ids_csv})"
                    );
                    let db = self.col().storage.db();
                    let mut stmt = db.prepare(&sql)?;
                    let mut map: HashMap<i64, BrowseRow> = HashMap::with_capacity(page_ids.len());
                    let mut query_rows = stmt.query([])?;
                    while let Some(r) = query_rows.next()? {
                        let nid: i64 = r.get(0)?;
                        let flds: String = r.get(1)?;
                        let tags: String = r.get(2)?;
                        let first_field = flds.split('\x1f').next().unwrap_or_default();
                        let tags_trimmed = tags.trim().to_string();
                        map.insert(
                            nid,
                            BrowseRow {
                                key: nid,
                                note_id: nid,
                                title: clean_title(first_field),
                                detail: tags_trimmed.clone(),
                                deck_name: String::new(),
                                state: BrowseCardState::New,
                                due: 0,
                                interval: 0,
                                flag: 0,
                                suspended: false,
                                buried: false,
                                tags: tags_trimmed,
                            },
                        );
                    }
                    for nid in page_ids {
                        if let Some(row) = map.remove(&nid) {
                            rows.push(row);
                        }
                    }
                }
                (ids.len(), offset)
            }
        };
        Ok(BrowsePage {
            rows,
            total,
            offset,
        })
    }

    pub fn bury_cards(&mut self, card_ids: &[i64]) -> Result<StudyView> {
        let cids: Vec<CardId> = card_ids.iter().copied().map(CardId).collect();
        let out = self
            .col_mut()
            .bury_or_suspend_cards(&cids, BuryOrSuspendMode::BuryUser)?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some(format!("Buried {} card(s).", out.output));
        Ok(view)
    }

    pub fn bury_notes(&mut self, note_ids: &[i64]) -> Result<StudyView> {
        let out = SchedulerService::bury_or_suspend_cards(
            self.col_mut(),
            BuryOrSuspendCardsRequest {
                card_ids: vec![],
                note_ids: note_ids.to_vec(),
                mode: anki_proto::scheduler::bury_or_suspend_cards_request::Mode::BuryUser as i32,
            },
        )?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some(format!("Buried {} card(s).", out.count));
        Ok(view)
    }

    pub fn suspend_cards(&mut self, card_ids: &[i64]) -> Result<StudyView> {
        let cids: Vec<CardId> = card_ids.iter().copied().map(CardId).collect();
        let out = self
            .col_mut()
            .bury_or_suspend_cards(&cids, BuryOrSuspendMode::Suspend)?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some(format!("Suspended {} card(s).", out.output));
        Ok(view)
    }

    pub fn suspend_notes(&mut self, note_ids: &[i64]) -> Result<StudyView> {
        let out = SchedulerService::bury_or_suspend_cards(
            self.col_mut(),
            BuryOrSuspendCardsRequest {
                card_ids: vec![],
                note_ids: note_ids.to_vec(),
                mode: anki_proto::scheduler::bury_or_suspend_cards_request::Mode::Suspend as i32,
            },
        )?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some(format!("Suspended {} card(s).", out.count));
        Ok(view)
    }

    pub fn unsuspend_cards(&mut self, card_ids: &[i64]) -> Result<StudyView> {
        let cids: Vec<CardId> = card_ids.iter().copied().map(CardId).collect();
        let _ = self.col_mut().unbury_or_unsuspend_cards(&cids)?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some("Cards unsuspended / unburied.".into());
        Ok(view)
    }

    pub fn set_user_flag(&mut self, card_ids: &[i64], flag: u32) -> Result<StudyView> {
        ensure!(flag <= 7, "Flag must be between 0 and 7.");
        let cids: Vec<CardId> = card_ids.iter().copied().map(CardId).collect();
        let out = self.col_mut().set_card_flag(&cids, flag)?;
        self.browse_index = None;
        let mut view = self.view(false)?;
        view.message = Some(format!("Updated flag on {} card(s).", out.output));
        Ok(view)
    }

    pub fn toggle_mark(&mut self, note_ids: &[i64]) -> Result<StudyView> {
        let nids: Vec<NoteId> = note_ids.iter().copied().map(NoteId).collect();
        let mut notes = Vec::with_capacity(nids.len());
        for nid in nids {
            if let Some(note) = self.col().storage.get_note(nid)? {
                notes.push(note);
            }
        }
        ensure!(!notes.is_empty(), "No matching notes found.");
        let all_marked = notes
            .iter()
            .all(|n| n.tags.iter().any(|t| t.eq_ignore_ascii_case("marked")));
        for note in &mut notes {
            if all_marked {
                note.tags.retain(|t| !t.eq_ignore_ascii_case("marked"));
            } else if !note.tags.iter().any(|t| t.eq_ignore_ascii_case("marked")) {
                note.tags.push("marked".into());
            }
        }
        let mut modified = 0usize;
        for mut note in notes {
            let _ = self.col_mut().update_note(&mut note)?;
            modified += 1;
        }
        self.browse_index = None;
        let mut view = self.view(false)?;
        view.message = Some(if all_marked {
            format!("Unmarked {modified} note(s).")
        } else {
            format!("Marked {modified} note(s).")
        });
        Ok(view)
    }

    pub fn remove_notes(&mut self, note_ids: &[i64]) -> Result<StudyView> {
        let nids: Vec<NoteId> = note_ids.iter().copied().map(NoteId).collect();
        let out = self.col_mut().remove_notes(&nids)?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some(format!("Deleted {} note(s).", out.output));
        Ok(view)
    }

    pub fn set_deck(&mut self, card_ids: &[i64], deck_id: i64) -> Result<StudyView> {
        let cids: Vec<CardId> = card_ids.iter().copied().map(CardId).collect();
        let out = self.col_mut().set_deck(&cids, DeckId(deck_id))?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some(format!("Moved {} card(s).", out.output));
        Ok(view)
    }

    pub fn forget_cards(
        &mut self,
        card_ids: &[i64],
        restore_position: bool,
        reset_counts: bool,
    ) -> Result<StudyView> {
        let cids: Vec<CardId> = card_ids.iter().copied().map(CardId).collect();
        let _ = self.col_mut().reschedule_cards_as_new(
            &cids,
            true,
            restore_position,
            reset_counts,
            None,
        )?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some("Cards reset to new.".into());
        Ok(view)
    }

    pub fn set_due_date(&mut self, card_ids: &[i64], days: &str) -> Result<StudyView> {
        let cids: Vec<CardId> = card_ids.iter().copied().map(CardId).collect();
        let _ = self.col_mut().set_due_date(&cids, days, None)?;
        self.browse_index = None;
        let mut view = self.view(true)?;
        view.message = Some(format!("Set due date to {days}."));
        Ok(view)
    }

    pub fn card_info(&mut self, card_id: i64) -> Result<CardInfo> {
        let stats = self.col_mut().card_stats(CardId(card_id))?;
        Ok(CardInfo {
            card_id: stats.card_id,
            note_id: stats.note_id,
            deck: stats.deck,
            original_deck: stats.original_deck,
            added: stats.added,
            first_review: stats.first_review,
            latest_review: stats.latest_review,
            due_date: stats.due_date,
            due_position: stats.due_position,
            interval: stats.interval,
            ease: stats.ease,
            reviews: stats.reviews,
            lapses: stats.lapses,
            average_secs: stats.average_secs,
            total_secs: stats.total_secs,
            card_type: stats.card_type,
            notetype: stats.notetype,
            stability: stats.memory_state.map(|m| m.stability),
            difficulty: stats.memory_state.map(|m| m.difficulty),
            fsrs_retrievability: stats.fsrs_retrievability,
            fsrs_enabled: stats.fsrs_enabled,
            desired_retention: stats.desired_retention,
            fsrs_params: stats.fsrs_params,
            preset: stats.preset,
            revlog: stats
                .revlog
                .into_iter()
                .map(|r| CardRevlogEntry {
                    time: r.time,
                    review_kind: r.review_kind,
                    button_chosen: r.button_chosen,
                    interval_secs: r.interval,
                    last_interval_secs: r.last_interval,
                    ease: r.ease,
                    taken_secs: r.taken_secs,
                    stability: r.memory_state.map(|m| m.stability),
                    difficulty: r.memory_state.map(|m| m.difficulty),
                })
                .collect(),
        })
    }

    pub fn note_types(&mut self) -> Result<Vec<NoteTypeChoice>> {
        let mut models: Vec<_> = self
            .col_mut()
            .get_all_notetypes()?
            .iter()
            .map(|nt| model_choice(nt))
            .collect();
        models.sort_by(|a, b| (a.name != "Basic", &a.name).cmp(&(b.name != "Basic", &b.name)));
        Ok(models)
    }

    pub fn note_draft(&mut self, id: i64) -> Result<NoteDraft> {
        let note = self
            .col()
            .storage
            .get_note(NoteId(id))?
            .context("The note no longer exists.")?;
        let model = self
            .col_mut()
            .get_notetype(note.notetype_id)?
            .context("The note type no longer exists.")?;
        Ok(NoteDraft {
            id,
            model: model_choice(&model),
            tags: note.tags.join(" "),
            fields: note.into_fields(),
        })
    }

    pub fn create_note(
        &mut self,
        deck: i64,
        model: i64,
        fields: Vec<String>,
        tags: String,
    ) -> Result<StudyView> {
        let deck = self
            .col_mut()
            .get_deck(DeckId(deck))?
            .context("The deck no longer exists.")?;
        ensure!(
            matches!(&deck.kind, DeckKind::Normal(_)),
            "Choose a normal deck."
        );
        let model = self
            .col_mut()
            .get_notetype(NotetypeId(model))?
            .context("The note type no longer exists.")?;
        ensure!(fields.len() == model.fields.len(), "The note type changed.");
        let mut note = Note::new(&model);
        set_fields(&mut note, fields, tags)?;
        let added = self.col_mut().add_note(&mut note, deck.id)?.output;
        self.browse_index = None;
        let mut view = self.refresh()?;
        view.message = Some(format!("Note added · {added} cards"));
        Ok(view)
    }

    pub fn edit_note(
        &mut self,
        id: i64,
        model: i64,
        fields: Vec<String>,
        tags: String,
    ) -> Result<StudyView> {
        let note = self
            .col()
            .storage
            .get_note(NoteId(id))?
            .context("The note no longer exists.")?;
        if note.notetype_id.0 != model {
            let mut info = self
                .col_mut()
                .notetype_change_info(note.notetype_id, NotetypeId(model))?;
            info.input.note_ids = vec![note.id];
            let _ = self.col_mut().change_notetype_of_notes(info.input)?;
        }
        let mut note = self
            .col()
            .storage
            .get_note(NoteId(id))?
            .context("The note no longer exists.")?;
        ensure!(
            fields.len() == note.fields().len(),
            "Field count does not match note type."
        );
        set_fields(&mut note, fields, tags)?;
        let _ = self.col_mut().update_note(&mut note)?;
        self.browse_index = None;
        let mut view = self.refresh()?;
        view.message = Some("Note saved".into());
        Ok(view)
    }

    pub fn create_deck(&mut self, name: &str) -> Result<StudyView> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Enter a deck name.");
        self.col_mut().get_or_create_normal_deck(name)?;
        self.browse_index = None;
        self.refresh()
    }

    pub fn rename_deck(&mut self, id: i64, name: &str) -> Result<StudyView> {
        ensure!(!name.trim().is_empty(), "Enter a deck name.");
        let _ = self.col_mut().rename_deck(DeckId(id), name.trim())?;
        self.browse_index = None;
        self.refresh()
    }

    pub fn delete_deck(&mut self, id: i64) -> Result<StudyView> {
        let out = self
            .col_mut()
            .remove_decks_and_child_decks(&[DeckId(id)])?;
        self.browse_index = None;
        let mut view = self.refresh()?;
        view.message = Some(format!("Deleted {} deck(s).", out.output));
        Ok(view)
    }

    pub fn get_deck_description(&mut self, id: i64) -> Result<String> {
        let deck = self
            .col_mut()
            .get_deck(DeckId(id))?
            .context("The deck no longer exists.")?;
        Ok(match &deck.kind {
            DeckKind::Normal(n) => n.description.clone(),
            DeckKind::Filtered(_) => String::new(),
        })
    }

    pub fn set_deck_description(&mut self, id: i64, description: &str) -> Result<StudyView> {
        let deck_arc = self
            .col_mut()
            .get_deck(DeckId(id))?
            .context("The deck no longer exists.")?;
        let mut deck = (*deck_arc).clone();
        let DeckKind::Normal(normal) = &mut deck.kind else {
            anyhow::bail!("Filtered decks do not have a normal deck description.");
        };
        normal.description = description.to_string();
        let _ = self.col_mut().update_deck(&mut deck)?;
        self.refresh()
    }

    pub fn get_deck_config(&mut self, deck_id: i64) -> Result<DeckOptions> {
        let state = self
            .col_mut()
            .get_deck_configs_for_update(DeckId(deck_id))?;
        let current = state
            .current_deck
            .context("Missing current deck in config response")?;
        let active_id = current.config_id;
        let cfg = state
            .all_config
            .into_iter()
            .find(|c| c.config.as_ref().is_some_and(|dc| dc.id == active_id))
            .and_then(|c| c.config)
            .context("Deck preset not found")?;
        let inner = cfg.config.unwrap_or_default();
        Ok(DeckOptions {
            preset_id: cfg.id,
            preset_name: cfg.name,
            new_per_day: inner.new_per_day,
            reviews_per_day: inner.reviews_per_day,
            learn_steps: inner.learn_steps,
            relearn_steps: inner.relearn_steps,
            fsrs_enabled: state.fsrs,
            desired_retention: inner.desired_retention,
            fsrs_params: inner.fsrs_params_6,
        })
    }

    pub fn update_deck_config(&mut self, deck_id: i64, options: DeckOptions) -> Result<StudyView> {
        let state = self
            .col_mut()
            .get_deck_configs_for_update(DeckId(deck_id))?;
        let current = state
            .current_deck
            .context("Missing current deck in config response")?;
        let mut target_config: Option<anki::deckconfig::DeckConfig> = None;
        for c in state.all_config {
            if let Some(dc) = c.config
                && dc.id == options.preset_id
            {
                let mut conv: anki::deckconfig::DeckConfig = dc.into();
                conv.name = options.preset_name.clone();
                conv.inner.new_per_day = options.new_per_day;
                conv.inner.reviews_per_day = options.reviews_per_day;
                conv.inner.learn_steps = options.learn_steps.clone();
                conv.inner.relearn_steps = options.relearn_steps.clone();
                conv.inner.desired_retention = options.desired_retention;
                if !options.fsrs_params.is_empty() {
                    conv.inner.fsrs_params_6 = options.fsrs_params.clone();
                }
                target_config = Some(conv);
                break;
            }
        }
        let target_config = target_config.context("Deck preset not found.")?;
        let _ = self
            .col_mut()
            .update_deck_configs(anki::deckconfig::UpdateDeckConfigsRequest {
                target_deck_id: DeckId(deck_id),
                configs: vec![target_config],
                removed_config_ids: vec![],
                mode: UpdateDeckConfigsMode::Normal,
                card_state_customizer: state.card_state_customizer,
                limits: current.limits.unwrap_or_default(),
                new_cards_ignore_review_limit: state.new_cards_ignore_review_limit,
                apply_all_parent_limits: state.apply_all_parent_limits,
                fsrs: options.fsrs_enabled,
                fsrs_reschedule: false,
                fsrs_health_check: state.fsrs_health_check,
            })?;
        self.refresh()
    }

    pub fn list_presets(&mut self) -> Result<Vec<DeckPreset>> {
        let deck_id = self.col_mut().get_current_deck()?.id;
        let state = self.col_mut().get_deck_configs_for_update(deck_id)?;
        Ok(state
            .all_config
            .into_iter()
            .filter_map(|c| {
                let use_count = c.use_count;
                c.config.map(|dc| DeckPreset {
                    id: dc.id,
                    name: dc.name,
                    use_count,
                })
            })
            .collect())
    }

    pub fn create_preset(&mut self, name: &str, clone_from_id: Option<i64>) -> Result<DeckPreset> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Enter a preset name.");
        let mut config = if let Some(id) = clone_from_id {
            self.col()
                .get_deck_config(anki::deckconfig::DeckConfigId(id), true)?
                .unwrap_or_default()
        } else {
            anki::deckconfig::DeckConfig::default()
        };
        config.id = anki::deckconfig::DeckConfigId(0);
        config.name = name.to_string();
        let deck_id = self.col_mut().get_current_deck()?.id;
        let state = self.col_mut().get_deck_configs_for_update(deck_id)?;
        let current = state
            .current_deck
            .context("Missing current deck in config response")?;
        let _ = self
            .col_mut()
            .update_deck_configs(anki::deckconfig::UpdateDeckConfigsRequest {
                target_deck_id: deck_id,
                configs: vec![config],
                removed_config_ids: vec![],
                mode: UpdateDeckConfigsMode::Normal,
                card_state_customizer: state.card_state_customizer,
                limits: current.limits.unwrap_or_default(),
                new_cards_ignore_review_limit: state.new_cards_ignore_review_limit,
                apply_all_parent_limits: state.apply_all_parent_limits,
                fsrs: state.fsrs,
                fsrs_reschedule: false,
                fsrs_health_check: state.fsrs_health_check,
            })?;
        // Find the newly created preset (highest ID with matching name)
        let created = self
            .list_presets()?
            .into_iter()
            .filter(|p| p.name == name)
            .max_by_key(|p| p.id)
            .context("Created preset not found")?;
        Ok(created)
    }

    pub fn rename_preset(&mut self, preset_id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Enter a preset name.");
        let mut config = self
            .col()
            .get_deck_config(anki::deckconfig::DeckConfigId(preset_id), false)?
            .context("Preset not found.")?;
        config.name = name.to_string();
        let deck_id = self.col_mut().get_current_deck()?.id;
        let state = self.col_mut().get_deck_configs_for_update(deck_id)?;
        let current = state
            .current_deck
            .context("Missing current deck in config response")?;
        let _ = self
            .col_mut()
            .update_deck_configs(anki::deckconfig::UpdateDeckConfigsRequest {
                target_deck_id: deck_id,
                configs: vec![config],
                removed_config_ids: vec![],
                mode: UpdateDeckConfigsMode::Normal,
                card_state_customizer: state.card_state_customizer,
                limits: current.limits.unwrap_or_default(),
                new_cards_ignore_review_limit: state.new_cards_ignore_review_limit,
                apply_all_parent_limits: state.apply_all_parent_limits,
                fsrs: state.fsrs,
                fsrs_reschedule: false,
                fsrs_health_check: state.fsrs_health_check,
            })?;
        Ok(())
    }

    pub fn delete_preset(&mut self, preset_id: i64) -> Result<()> {
        DeckConfigService::remove_deck_config(
            self.col_mut(),
            anki_proto::deck_config::DeckConfigId { dcid: preset_id },
        )?;
        Ok(())
    }

    pub fn assign_preset(&mut self, deck_id: i64, preset_id: i64) -> Result<StudyView> {
        ensure!(
            self.col()
                .get_deck_config(anki::deckconfig::DeckConfigId(preset_id), false)?
                .is_some(),
            "Preset not found."
        );
        let deck_arc = self
            .col_mut()
            .get_deck(DeckId(deck_id))?
            .context("The deck no longer exists.")?;
        let mut deck = (*deck_arc).clone();
        let DeckKind::Normal(normal) = &mut deck.kind else {
            anyhow::bail!("Filtered decks do not use presets.");
        };
        normal.config_id = preset_id;
        let _ = self.col_mut().update_deck(&mut deck)?;
        self.refresh()
    }

    pub fn optimize_fsrs(&mut self, deck_id: i64) -> Result<Vec<f32>> {
        let deck = self
            .col_mut()
            .get_deck(DeckId(deck_id))?
            .context("The deck no longer exists.")?;
        let opts = self.get_deck_config(deck_id)?;
        let resp = SchedulerService::compute_fsrs_params(
            self.col_mut(),
            ComputeFsrsParamsRequest {
                search: format!("deck:\"{}\"", deck.human_name()),
                ignore_revlogs_before_ms: 0,
                current_params: opts.fsrs_params,
                num_of_relearning_steps: opts.relearn_steps.len() as u32,
                health_check: false,
            },
        )?;
        Ok(resp.params)
    }

    pub fn create_filtered_deck(&mut self, cfg: FilteredDeckConfig) -> Result<(i64, StudyView)> {
        let name = cfg.name.trim().to_string();
        ensure!(!name.is_empty(), "Enter a filtered deck name.");
        let mut filtered = DecksService::get_or_create_filtered_deck(
            self.col_mut(),
            anki_proto::decks::DeckId { did: 0 },
        )?;
        apply_filtered_config(&mut filtered, name, cfg);
        let out = DecksService::add_or_update_filtered_deck(self.col_mut(), filtered)?;
        self.browse_index = None;
        let view = self.refresh()?;
        Ok((out.id, view))
    }

    pub fn update_filtered_deck(
        &mut self,
        deck_id: i64,
        cfg: FilteredDeckConfig,
    ) -> Result<StudyView> {
        let name = cfg.name.trim().to_string();
        ensure!(!name.is_empty(), "Enter a filtered deck name.");
        let mut filtered = DecksService::get_or_create_filtered_deck(
            self.col_mut(),
            anki_proto::decks::DeckId { did: deck_id },
        )?;
        apply_filtered_config(&mut filtered, name, cfg);
        let _ = DecksService::add_or_update_filtered_deck(self.col_mut(), filtered)?;
        self.browse_index = None;
        self.refresh()
    }

    pub fn rebuild_filtered_deck(&mut self, deck_id: i64) -> Result<StudyView> {
        let out = self.col_mut().rebuild_filtered_deck(DeckId(deck_id))?;
        self.browse_index = None;
        let mut view = self.refresh()?;
        view.message = Some(format!("Rebuilt filtered deck · {} card(s).", out.output));
        Ok(view)
    }

    pub fn empty_filtered_deck(&mut self, deck_id: i64) -> Result<StudyView> {
        let _ = self.col_mut().empty_filtered_deck(DeckId(deck_id))?;
        self.browse_index = None;
        let mut view = self.refresh()?;
        view.message = Some("Emptied filtered deck.".into());
        Ok(view)
    }

    pub fn add_media_file(&mut self, path: &Path) -> Result<String> {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("Media filename must be valid UTF-8.")?;
        let data = std::fs::read(path)?;
        let stored = self.col().media()?.add_file(name, &data)?;
        self.image_cache.clear();
        Ok(stored.to_string())
    }

    pub fn unused_media(&mut self) -> Result<Vec<String>> {
        let CheckMediaResponse { unused, .. } = MediaService::check_media(self.col_mut())?;
        Ok(unused)
    }

    pub fn trash_media(&mut self, files: &[String]) -> Result<()> {
        MediaService::trash_media_files(
            self.col_mut(),
            TrashMediaFilesRequest {
                fnames: files.to_vec(),
            },
        )?;
        self.image_cache.clear();
        Ok(())
    }
}

fn apply_filtered_config(
    filtered: &mut FilteredDeckForUpdate,
    name: String,
    cfg: FilteredDeckConfig,
) {
    filtered.name = name;
    let config = filtered.config.get_or_insert_with(Default::default);
    config.reschedule = cfg.reschedule;
    config.search_terms = vec![FilteredSearchTerm {
        search: cfg.search,
        limit: cfg.limit,
        order: cfg.order,
    }];
    if let Some((search, limit, order)) = cfg.second_search {
        config.search_terms.push(FilteredSearchTerm {
            search,
            limit,
            order,
        });
    }
}

fn model_choice(model: &anki::notetype::Notetype) -> NoteTypeChoice {
    NoteTypeChoice {
        id: model.id.0,
        name: model.name.clone(),
        fields: model.fields.iter().map(|f| f.name.clone()).collect(),
    }
}

fn set_fields(note: &mut Note, fields: Vec<String>, tags: String) -> Result<()> {
    ensure!(
        fields.iter().any(|field| !field.trim().is_empty()),
        "Fill in at least one field."
    );
    for (index, value) in fields.into_iter().enumerate() {
        note.set_field(index, value)?;
    }
    let mut seen = HashSet::new();
    note.tags = tags
        .split_whitespace()
        .filter(|tag| seen.insert(tag.to_ascii_lowercase()))
        .map(str::to_owned)
        .collect();
    Ok(())
}

fn page_offset(offset: usize, total: usize) -> usize {
    offset.min(total.saturating_sub(1)) / BrowsePage::SIZE * BrowsePage::SIZE
}

fn clean_title(field: &str) -> String {
    let text = anki::text::html_to_text_line(field, true);
    text.trim()
        .chars()
        .take(250)
        .map(|ch| {
            if matches!(ch, '\r' | '\n' | '\t') {
                ' '
            } else {
                ch
            }
        })
        .collect()
}
