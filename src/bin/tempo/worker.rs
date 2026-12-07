use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread;

use anyhow::{Context, Result};
use futures_channel::oneshot;
use tempo_review::study::{
    DeckOptions, FilteredDeckConfig, Rating, StudySession, StudyView,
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
}

type CollectionJob = Box<dyn FnOnce(Option<&mut StudySession>) + Send>;

enum Job {
    Study(Request, oneshot::Sender<Result<StudyView>>),
    Read(CollectionJob),
}

pub struct Worker {
    inbox: Sender<Job>,
}

impl Worker {
    pub fn start() -> Result<Self> {
        let (inbox, jobs) = mpsc::channel();
        thread::Builder::new()
            .name("tempo-collection".into())
            .spawn(move || {
                let mut session: Option<StudySession> = None;
                for job in jobs {
                    let (request, reply) = match job {
                        Job::Study(request, reply) => (request, reply),
                        Job::Read(operation) => {
                            operation(session.as_mut());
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
        let _ = self.inbox.send(Job::Read(Box::new(move |session| {
            let response = session
                .context("Open a collection first.")
                .and_then(fn_on_worker);
            let _ = reply.send(response);
        })));
        result
    }

    pub fn submit(&self, request: Request) -> oneshot::Receiver<Result<StudyView>> {
        let (reply, result) = oneshot::channel();
        let _ = self.inbox.send(Job::Study(request, reply));
        result
    }
}
