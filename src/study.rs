mod library;
pub use library::{
    BrowseCardState, BrowseMode, BrowsePage, BrowseRow, CardInfo, CardRevlogEntry,
    CustomStudyCramKind, CustomStudyPreset, DeckOptions, DeckPreset, FilteredDeckConfig, NoteDraft,
    NoteTypeChoice, SortMode, StatsSummary,
};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anki::collection::{Collection, CollectionBuilder};
use anki::notes::Note;
use anki::ops::Op;
use anki::prelude::{CardId, DeckId, TimestampMillis, TimestampSecs};
pub use anki::scheduler::answering::Rating;
use anki::scheduler::{answering::CardAnswer, states::SchedulingStates};
use anki::services::CardRenderingService;
use anki_proto::card_rendering::{CompareAnswerRequest, ExtractClozeForTypingRequest};
use anki_proto::decks::DeckTreeNode;
use anki_proto::import_export::{ExportAnkiPackageOptions, ImportAnkiPackageOptions};
use anyhow::{Context, Result, ensure};

use crate::presentation::{Presentation, classify, type_field, web_card};

#[derive(Default, Debug, Clone, Copy)]
pub struct Counts {
    pub new: usize,
    pub learning: usize,
    pub review: usize,
}

impl Counts {
    pub fn total(self) -> usize {
        self.new + self.learning + self.review
    }
}

#[derive(Debug)]
pub struct Deck {
    pub id: i64,
    pub name: String,
    pub depth: u32,
    pub total_cards: u32,
    pub counts: Counts,
}

#[derive(Debug)]
pub struct ReviewCard {
    pub ticket: u64,
    pub card_id: i64,
    pub note_id: i64,
    pub flag: u8,
    pub marked: bool,
    pub deck: String,
    pub presentation: Presentation,
    pub intervals: [String; 4],
}

#[derive(Debug)]
pub struct StudyView {
    pub deck: i64,
    pub name: String,
    pub decks: Arc<[Deck]>,
    pub counts: Counts,
    pub completed: usize,
    pub card: Option<ReviewCard>,
    pub card_error: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub media: Arc<Path>,
    pub message: Option<String>,
}

impl StudyView {
    pub fn is_empty_collection(&self) -> bool {
        self.decks.iter().all(|deck| deck.total_cards == 0)
    }
}

struct Typing {
    expected: String,
    combining: bool,
    ignore_case: bool,
}

struct Pending {
    ticket: u64,
    id: CardId,
    states: SchedulingStates,
    typing: Option<Typing>,
}

struct NextQueued {
    card: anki::card::Card,
    states: SchedulingStates,
    deck: String,
}

struct PrefetchedCard {
    id: CardId,
    card: ReviewCard,
    typing: Option<Typing>,
}

const MAX_IMAGE_CACHE_ENTRIES: usize = 2048;

static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);

/// Confine this object to one worker or actor. The view can cross threads.
pub struct StudySession {
    collection: Option<Collection>,
    path: PathBuf,
    media: Arc<Path>,
    media_db: PathBuf,
    decks: Arc<[Deck]>,
    pending: Option<Pending>,
    next_queued: Option<NextQueued>,
    prefetched: Option<PrefetchedCard>,
    completed: usize,
    day: Option<u32>,
    browse_index: Option<library::BrowseIndex>,
    deck_names: Option<HashMap<i64, String>>,
    last_stats: Option<(String, u32, anki_proto::stats::GraphsResponse)>,
    sync_auth: Option<anki::sync::login::SyncAuth>,
    image_cache: HashMap<PathBuf, bool>,
}

impl StudySession {
    pub fn open(path: &Path, create: bool, demo: bool) -> Result<Self> {
        ensure!(extension_is(path, "anki2"), "Choose an .anki2 collection.");
        Self::open_at(path, None, create, demo)
    }

    /// Opens the collection using paths supplied by its host, such as an iOS app container.
    pub fn open_with_media_paths(
        path: &Path,
        media: &Path,
        media_db: &Path,
        create: bool,
    ) -> Result<Self> {
        Self::open_at(path, Some((media, media_db)), create, false)
    }

    fn open_at(
        path: &Path,
        media_paths: Option<(&Path, &Path)>,
        create: bool,
        demo: bool,
    ) -> Result<Self> {
        let existed = path.is_file();
        ensure!(existed || create, "The selected collection does not exist.");
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if create {
            fs::create_dir_all(parent)?;
        }
        let path = if existed {
            path.canonicalize()?
        } else {
            parent
                .canonicalize()?
                .join(path.file_name().context("Missing collection filename")?)
        };
        let (media, media_db) = media_paths
            .map(|(dir, db)| (dir.to_path_buf(), db.to_path_buf()))
            .unwrap_or_else(|| (path.with_extension("media"), path.with_extension("mdb")));
        fs::create_dir_all(&media)?;
        let mut collection = CollectionBuilder::new(&path)
            .set_media_paths(media.clone(), media_db.clone())
            .build()
            .with_context(|| format!("Could not open {}", path.display()))?;
        if demo && !existed {
            seed_demo(&mut collection)?;
        }
        let sync_auth = load_sync_auth(&sync_auth_path(&path));
        Ok(Self {
            collection: Some(collection),
            path,
            media: Arc::from(media.canonicalize()?),
            media_db,
            decks: Arc::from([]),
            pending: None,
            next_queued: None,
            prefetched: None,
            completed: 0,
            day: None,
            browse_index: None,
            deck_names: None,
            last_stats: None,
            sync_auth,
            image_cache: HashMap::new(),
        })
    }

    pub(crate) fn col(&self) -> &Collection {
        self.collection
            .as_ref()
            .expect("collection is open unless full sync failed")
    }

    pub(crate) fn col_mut(&mut self) -> &mut Collection {
        self.collection
            .as_mut()
            .expect("collection is open unless full sync failed")
    }

    pub(crate) fn reopen_collection(&mut self) -> Result<()> {
        if self.collection.is_none() {
            let collection = CollectionBuilder::new(&self.path)
                .set_media_paths(self.media.to_path_buf(), self.media_db.clone())
                .build()
                .with_context(|| format!("Could not reopen {}", self.path.display()))?;
            self.collection = Some(collection);
        }
        Ok(())
    }

    /// Restores an Anki backup to a new collection without replacing a live database.
    pub fn restore_package(package: &Path, parent: &Path) -> Result<Self> {
        ensure!(
            extension_is(package, "colpkg"),
            "Choose an .colpkg collection package."
        );
        fs::create_dir_all(parent)?;
        let staging = tempfile::Builder::new()
            .prefix("Restored-")
            .tempdir_in(parent.canonicalize()?)?;
        let path = staging.path().join("collection.anki2");
        anki::import_export::package::import_colpkg(
            package.to_str().context("Backup path must be UTF-8.")?,
            path.to_str().context("Destination path must be UTF-8.")?,
            &path.with_extension("media"),
            &path.with_extension("mdb"),
            Default::default(),
        )?;
        let session = Self::open(&path, false, false)?;
        let _ = staging.keep();
        Ok(session)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    #[cfg(feature = "mcp")]
    pub(crate) fn pending_ticket(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.ticket)
    }

    #[cfg(feature = "mcp")]
    pub(crate) fn add_media_bytes(&mut self, filename: &str, data: &[u8]) -> Result<String> {
        let stored = self.col().media()?.add_file(filename, data)?;
        self.image_cache.clear();
        Ok(stored.to_string())
    }

    pub(crate) fn invalidate_study_caches(&mut self) {
        self.browse_index = None;
        self.last_stats = None;
        self.next_queued = None;
        self.prefetched = None;
    }

    pub(crate) fn invalidate_all_caches(&mut self) {
        self.invalidate_study_caches();
        self.deck_names = None;
    }

    pub fn prefetch_next(&mut self) {
        if self.prefetched.is_some() {
            return;
        }
        let Some(next) = self.next_queued.take() else {
            return;
        };
        let id = next.card.id();
        if let Ok((card, typing)) = self.prepare_card(next.card, &next.states, next.deck) {
            self.prefetched = Some(PrefetchedCard { id, card, typing });
        }
    }

    pub fn refresh(&mut self) -> Result<StudyView> {
        self.view(true)
    }

    pub fn select(&mut self, id: i64) -> Result<StudyView> {
        let id = DeckId(id);
        ensure!(
            self.col_mut().get_deck(id)?.is_some(),
            "That deck no longer exists."
        );
        if id != self.col_mut().get_current_deck()?.id {
            let _ = self.col_mut().set_current_deck(id)?;
            self.completed = 0;
            self.next_queued = None;
            self.prefetched = None;
        }
        self.view(true)
    }

    pub fn grade(&mut self, ticket: u64, rating: Rating, milliseconds: u32) -> Result<StudyView> {
        let current = self
            .pending
            .as_ref()
            .context("Refresh the study queue to continue.")?;
        ensure!(
            current.ticket == ticket,
            "This card has already left the queue."
        );
        let states = &current.states;
        let new_state = match rating {
            Rating::Again => &states.again,
            Rating::Hard => &states.hard,
            Rating::Good => &states.good,
            Rating::Easy => &states.easy,
        };
        let card_id = current.id;
        let mut answer = CardAnswer {
            card_id,
            current_state: states.current,
            new_state: *new_state,
            rating,
            answered_at: TimestampMillis::now(),
            milliseconds_taken: milliseconds,
            custom_data: None,
            from_queue: true,
        };
        let _ = self.col_mut().answer_card(&mut answer)?;
        self.pending = None;
        self.last_stats = None;
        self.completed += 1;
        self.view(false)
    }

    pub fn compare(&mut self, ticket: u64, input: String) -> Result<String> {
        let pending = self
            .pending
            .as_ref()
            .filter(|card| card.ticket == ticket)
            .context("This card has already left the queue.")?;
        let typing = pending
            .typing
            .as_ref()
            .context("This card has no typed answer.")?;
        let req = CompareAnswerRequest {
            expected: typing.expected.clone(),
            provided: input.chars().take(4096).collect(),
            combining: typing.combining,
            ignore_case: typing.ignore_case,
        };
        let result = self.col_mut().compare_answer(req)?;
        Ok(result.val)
    }

    pub fn undo_review(&mut self) -> Result<StudyView> {
        self.undo()
    }

    pub fn undo(&mut self) -> Result<StudyView> {
        let status = self.col().undo_status();
        let op = status.undo.context("There is nothing to undo.")?;
        let is_answer = matches!(op, Op::AnswerCard);
        let _ = self.col_mut().undo()?;
        if is_answer {
            self.completed = self.completed.saturating_sub(1);
        }
        self.invalidate_all_caches();
        let mut view = self.view(!is_answer)?;
        view.message = Some(format!("Undid {}", op.describe(self.col().tr())));
        Ok(view)
    }

    pub fn redo(&mut self) -> Result<StudyView> {
        let status = self.col().undo_status();
        let op = status.redo.context("There is nothing to redo.")?;
        let is_answer = matches!(op, Op::AnswerCard);
        let _ = self.col_mut().redo()?;
        if is_answer {
            self.completed += 1;
        }
        self.invalidate_all_caches();
        let mut view = self.view(!is_answer)?;
        view.message = Some(format!("Redid {}", op.describe(self.col().tr())));
        Ok(view)
    }

    pub fn export_apkg(
        &mut self,
        path: &Path,
        query: &str,
        with_scheduling: bool,
        with_media: bool,
        with_deck_configs: bool,
    ) -> Result<()> {
        ensure!(extension_is(path, "apkg"), "Choose an .apkg destination.");
        self.col_mut().export_apkg(
            path,
            ExportAnkiPackageOptions {
                with_media,
                with_scheduling,
                with_deck_configs,
                legacy: false,
            },
            query,
            None,
        )?;
        Ok(())
    }

    pub fn export_colpkg(&mut self, path: &Path, with_media: bool, legacy: bool) -> Result<()> {
        ensure!(
            extension_is(path, "colpkg"),
            "Choose a .colpkg destination."
        );
        let col = self
            .collection
            .take()
            .context("Collection is not currently open.")?;
        let res = col.export_colpkg(path, with_media, legacy);
        self.reopen_collection()?;
        res?;
        Ok(())
    }

    pub fn import(&mut self, path: &Path) -> Result<StudyView> {
        ensure!(extension_is(path, "apkg"), "Choose an .apkg deck package.");
        let log = self
            .col_mut()
            .import_apkg(
                path,
                ImportAnkiPackageOptions {
                    with_scheduling: true,
                    with_deck_configs: true,
                    ..Default::default()
                },
            )?
            .output;
        self.pending = None;
        self.invalidate_all_caches();
        self.image_cache.clear();

        let mut view = self.refresh()?;
        if view.counts.total() == 0
            && let Some(deck) = view.decks.iter().find(|deck| deck.counts.total() > 0)
        {
            view = self.select(deck.id)?;
        }
        let skipped = log
            .found_notes
            .saturating_sub((log.new.len() + log.updated.len()) as u32);
        view.message = Some(format!(
            "Import finished · {} added · {} updated · {skipped} unchanged",
            log.new.len(),
            log.updated.len(),
        ));
        Ok(view)
    }

    fn view(&mut self, reload_decks: bool) -> Result<StudyView> {
        self.pending = None;
        self.next_queued = None;
        let prefetched = self.prefetched.take();
        let day = self.col_mut().timing_today()?.days_elapsed;
        let new_day = self.day.replace(day) != Some(day);
        if new_day {
            self.completed = 0;
        }

        let current = self.col_mut().get_current_deck()?;
        let queue = self.col_mut().get_queued_cards(2, false)?;
        let counts = Counts {
            new: queue.new_count,
            learning: queue.learning_count,
            review: queue.review_count,
        };
        if new_day || reload_decks || self.decks.is_empty() {
            let mut decks = Vec::new();
            flatten(
                self.col_mut().deck_tree(Some(TimestampSecs::now()))?,
                &mut decks,
            );
            self.decks = decks.into();
        }

        let mut card = None;
        let mut card_error = None;
        let mut cards_iter = queue.cards.into_iter();
        if let Some(queued) = cards_iter.next() {
            let queued_id = queued.card.id();
            let prepared_res = match prefetched {
                Some(mut hit) if hit.id == queued_id => {
                    match self.col_mut().describe_next_states(&queued.states) {
                        Ok(desc) => match desc.try_into().ok() {
                            Some(intervals) => {
                                hit.card.intervals = intervals;
                                hit.card.deck = queued.context.deck_name;
                                Ok((hit.card, hit.typing))
                            }
                            None => self.prepare_card(
                                queued.card,
                                &queued.states,
                                queued.context.deck_name,
                            ),
                        },
                        Err(e) => Err(e.into()),
                    }
                }
                _ => self.prepare_card(queued.card, &queued.states, queued.context.deck_name),
            };
            match prepared_res {
                Ok((prepared, typing)) => {
                    self.pending = Some(Pending {
                        ticket: prepared.ticket,
                        id: queued_id,
                        states: queued.states,
                        typing,
                    });
                    card = Some(prepared);
                }
                Err(error) => card_error = Some(format!("{error:#}")),
            }
        }
        if let Some(second) = cards_iter.next() {
            self.next_queued = Some(NextQueued {
                card: second.card,
                states: second.states,
                deck: second.context.deck_name,
            });
        }

        let undo_status = self.col().undo_status();
        let tr = self.col().tr();
        let can_undo = undo_status.undo.is_some();
        let can_redo = undo_status.redo.is_some();
        let undo_label = undo_status.undo.map(|op| op.describe(tr));
        let redo_label = undo_status.redo.map(|op| op.describe(tr));

        Ok(StudyView {
            deck: current.id.0,
            name: current.human_name(),
            decks: self.decks.clone(),
            counts,
            completed: self.completed,
            card,
            card_error,
            can_undo,
            can_redo,
            undo_label,
            redo_label,
            media: self.media.clone(),
            message: None,
        })
    }

    fn prepare_card(
        &mut self,
        card: anki::card::Card,
        states: &SchedulingStates,
        deck: String,
    ) -> Result<(ReviewCard, Option<Typing>)> {
        let id = card.id();
        let note_id = card.note_id();
        let template_idx = card.template_idx();
        let intervals = self
            .col_mut()
            .describe_next_states(states)?
            .try_into()
            .ok()
            .context("Anki returned an unexpected set of answer intervals.")?;
        let note = self
            .col()
            .storage
            .get_note(note_id)?
            .context("Missing note")?;
        let notetype = self
            .col_mut()
            .get_notetype(note.notetype_id)?
            .context("Missing note type")?;
        let template = match notetype.config.kind() {
            anki_proto::notetypes::notetype::config::Kind::Normal => {
                notetype.templates.get(template_idx as usize)
            }
            anki_proto::notetypes::notetype::config::Kind::Cloze => notetype.templates.first(),
        }
        .context("Missing template")?;
        let rendered = self
            .col_mut()
            .render_card(&note, &card, &notetype, template, false, false)?;
        let typing = match type_field(&rendered.question()) {
            Some(pattern) => self.typing(&note, &notetype, template_idx, pattern)?,
            None => None,
        };
        let mut presentation = classify(
            &rendered.question(),
            &rendered.answer(),
            &rendered.css,
            rendered.latex_svg,
            u32::from(template_idx) + 1,
            self.col().tr(),
        );
        if let Presentation::Native(native_card) = &presentation {
            let image_names: Vec<PathBuf> = [&native_card.front, &native_card.back]
                .into_iter()
                .filter_map(|face| face.image.as_ref())
                .map(|name| self.media.join(name))
                .collect();
            if image_names
                .iter()
                .any(|path| !self.native_raster_fits_cached(path))
            {
                presentation = web_card(
                    &rendered.question(),
                    &rendered.answer(),
                    &rendered.css,
                    rendered.latex_svg,
                    u32::from(template_idx) + 1,
                    self.col().tr(),
                );
            }
        }
        if let Presentation::Web(web) = &mut presentation {
            web.has_typing = typing.is_some();
        }
        let marked = note.tags.iter().any(|t| t.eq_ignore_ascii_case("marked"));
        let proto_card: anki_proto::cards::Card = card.into();
        let flag = (proto_card.flags & 7) as u8;
        Ok((
            ReviewCard {
                ticket: NEXT_TICKET.fetch_add(1, Ordering::Relaxed),
                card_id: id.0,
                note_id: note_id.0,
                flag,
                marked,
                deck,
                presentation,
                intervals,
            },
            typing,
        ))
    }

    fn native_raster_fits_cached(&mut self, path: &Path) -> bool {
        if let Some(&cached) = self.image_cache.get(path) {
            return cached;
        }
        if self.image_cache.len() >= MAX_IMAGE_CACHE_ENTRIES {
            self.image_cache.clear();
        }
        let fits = native_raster_fits(path);
        self.image_cache.insert(path.to_path_buf(), fits);
        fits
    }

    fn typing(
        &mut self,
        note: &Note,
        notetype: &anki::notetype::Notetype,
        template: u16,
        pattern: &str,
    ) -> Result<Option<Typing>> {
        let (modifiers, name) = pattern.rsplit_once(':').unwrap_or(("", pattern));
        let Some(index) = notetype.fields.iter().position(|field| field.name == name) else {
            return Ok(None);
        };
        let mut expected = note.fields()[index].clone();
        if modifiers.split(':').any(|modifier| modifier == "cloze") {
            expected = self
                .col_mut()
                .extract_cloze_for_typing(ExtractClozeForTypingRequest {
                    text: expected,
                    ordinal: u32::from(template) + 1,
                })?
                .val;
        }
        Ok((!expected.is_empty()).then(|| Typing {
            expected,
            combining: !modifiers.split(':').any(|modifier| modifier == "nc"),
            ignore_case: modifiers.split(':').any(|modifier| modifier == "ci"),
        }))
    }
}

pub(crate) fn sync_auth_path(collection_path: &Path) -> PathBuf {
    collection_path.with_extension("tempo-sync")
}

pub(crate) fn load_sync_auth(path: &Path) -> Option<anki::sync::login::SyncAuth> {
    let text = fs::read_to_string(path).ok()?;
    let mut hkey = None;
    let mut endpoint = None;
    let mut io_timeout_secs = None;
    for line in text.lines() {
        if let Some((key, val)) = line.split_once('=') {
            match key {
                "hkey" if !val.is_empty() => hkey = Some(val.to_string()),
                "endpoint" if !val.is_empty() => endpoint = val.parse().ok(),
                "io_timeout_secs" => io_timeout_secs = val.parse().ok(),
                _ => {}
            }
        }
    }
    Some(anki::sync::login::SyncAuth {
        hkey: hkey?,
        endpoint,
        io_timeout_secs,
    })
}

pub(crate) fn save_sync_auth(path: &Path, auth: &anki::sync::login::SyncAuth) -> Result<()> {
    let mut out = format!("hkey={}\n", auth.hkey);
    if let Some(ep) = &auth.endpoint {
        out.push_str(&format!("endpoint={ep}\n"));
    }
    if let Some(timeout) = auth.io_timeout_secs {
        out.push_str(&format!("io_timeout_secs={timeout}\n"));
    }
    fs::write(path, out)?;
    Ok(())
}

fn extension_is(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
}

fn native_raster_fits(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_file() && meta.len() <= 12 * 1024 * 1024)
        && imagesize::size(path).is_ok_and(|size| {
            size.width > 0
                && size.height > 0
                && size.width <= 4096
                && size.height <= 4096
                && size.width * size.height <= 4_194_304
        })
}

fn flatten(root: DeckTreeNode, decks: &mut Vec<Deck>) {
    for child in root.children {
        decks.push(Deck {
            id: child.deck_id,
            name: child.name.clone(),
            depth: child.level.saturating_sub(1),
            total_cards: child.total_in_deck,
            counts: Counts {
                new: child.new_count as usize,
                learning: child.learn_count as usize,
                review: child.review_count as usize,
            },
        });
        flatten(child, decks);
    }
}

fn seed_demo(col: &mut Collection) -> Result<()> {
    let basic = col
        .get_notetype_by_name("Basic")?
        .context("Missing stock Basic note type")?;
    let french = col.get_or_create_normal_deck("Everyday French")?.id;
    let web = col.get_or_create_normal_deck("Template Lab")?.id;
    let math = col.get_or_create_normal_deck("Mathematics")?.id;
    let geography = col.get_or_create_normal_deck("World Geography")?.id;
    for (deck, cards) in [
        (
            french,
            &[
                ("How do you say “See you tomorrow” in French?", "À demain !"),
                (
                    "How do you say “I’d like a coffee” in French?",
                    "Je voudrais un café.",
                ),
                ("What does “Il fait beau” mean?", "The weather is nice."),
                (
                    "How do you ask “Where is the station?” in French?",
                    "Où est la gare ?",
                ),
                ("How do you say “Of course” in French?", "Bien sûr."),
                ("What does “Je suis en retard” mean?", "I’m late."),
            ][..],
        ),
        (math, &[(r"What is \(\frac{d}{dx}x^2\)?", r"\(2x\)")]),
        (
            geography,
            &[
                ("What is the capital of New Zealand?", "Wellington"),
                ("Which river runs through Budapest?", "The Danube"),
                ("What is the world’s largest island?", "Greenland"),
            ],
        ),
        (
            web,
            &[(
                r#"<style>.demo {border:0; padding:12px 20px; border-radius:12px; background:#dceafb; color:#164875; font:inherit; cursor:pointer}</style>
<h2>Which planet has the shortest day?</h2><button class="demo" onclick="this.nextElementSibling.hidden=false">Show a hint</button><p hidden>Its Great Red Spot is a giant storm.</p>"#,
                "<p><strong>Jupiter</strong> rotates about once every ten hours.</p>",
            )],
        ),
    ] {
        for &(front, back) in cards {
            let mut note = Note::new(&basic);
            note.set_field(0, front)?;
            note.set_field(1, back)?;
            let _ = col.add_note(&mut note, deck)?;
        }
    }
    let typed_deck = col.get_or_create_normal_deck("Type the Answer")?.id;
    let mut typed_model = basic.as_ref().clone();
    typed_model.id = Default::default();
    typed_model.name = "Tempo Demo Typed Answer".into();
    typed_model.templates[0].config.q_format = "{{Front}}<br>{{type:Back}}".into();
    typed_model.templates[0].config.a_format = "{{FrontSide}}<hr id=answer>{{Back}}".into();
    let _ = col.add_notetype(&mut typed_model, false)?;
    let mut note = Note::new(&typed_model);
    note.set_field(0, "Type the Japanese for “thank you”.")?;
    note.set_field(1, "ありがとう")?;
    let _ = col.add_note(&mut note, typed_deck)?;
    let occlusion = col.get_or_create_normal_deck("Image Occlusion")?.id;
    let _ = col.set_current_deck(occlusion)?;
    let image = col.media()?.add_file(
        "tempo-tricolor.png",
        include_bytes!("../assets/demo/tricolor.png"),
    )?;
    let _ = col.add_image_occlusion_notetype()?;
    let model = col
        .get_notetype_by_name("Image Occlusion")?
        .context("Missing stock image occlusion note type")?;
    let mut note = Note::new(&model);
    note.set_field(
        0,
        "{{c1::image-occlusion:rect:left=.6667:top=0:width=.3333:height=1}}",
    )?;
    note.set_field(1, format!("<img src=\"{image}\">"))?;
    note.set_field(2, "What color completes the French flag?")?;
    let _ = col.add_note(&mut note, occlusion)?;
    let native_media = col.get_or_create_normal_deck("Native Cards")?.id;
    for (front, back) in [
        (
            "<b>Which sea</b> lies between <i>Europe</i> and Africa?<br>Give its full name.",
            "<b>The Mediterranean Sea</b>",
        ),
        ("<img src=\"tempo-tricolor.png\">", "France"),
    ] {
        let mut note = Note::new(&basic);
        note.set_field(0, front)?;
        note.set_field(1, back)?;
        let _ = col.add_note(&mut note, native_media)?;
    }
    let _ = col.set_current_deck(french)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grades_persists_undoes_and_rejects_stale_answers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.anki2");
        let mut study = StudySession::open(&path, true, true)?;
        let before = study.refresh()?;
        assert_eq!(before.name, "Everyday French");
        assert!(!before.is_empty_collection());
        assert_eq!(before.counts.new, 6);
        let card = before.card.unwrap();
        assert!(matches!(card.presentation, Presentation::Native(_)));
        assert!(card.intervals.iter().all(|label| !label.is_empty()));
        let after = study.grade(card.ticket, Rating::Easy, 2000)?;
        assert_eq!(after.counts.new, 5);
        assert_eq!(after.completed, 1);
        assert!(study.grade(card.ticket, Rating::Easy, 1).is_err());
        let undone = study.undo_review()?;
        assert_eq!(undone.counts.new, 6);
        assert_eq!(undone.completed, 0);
        let _ = study.grade(undone.card.unwrap().ticket, Rating::Easy, 2000)?;
        drop(study);
        assert_eq!(
            StudySession::open(&path, false, false)?
                .refresh()?
                .counts
                .new,
            5
        );
        Ok(())
    }

    #[test]
    fn compares_typed_answer_and_restores_full_collection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source_path = dir.path().join("source.anki2");
        let mut source = StudySession::open(&source_path, true, true)?;
        let typed = source
            .refresh()?
            .decks
            .iter()
            .find(|deck| deck.name == "Type the Answer")
            .unwrap()
            .id;
        let card = source.select(typed)?.card.unwrap();
        let Presentation::Web(web) = card.presentation else {
            panic!("expected typing WebView")
        };
        assert!(web.has_typing);
        assert!(web.document(false, None).contains("Your answer"));
        let diff = source.compare(card.ticket, "ありがとう".into())?;
        assert!(diff.contains("typeGood"));
        assert!(
            web.document(true, Some(&diff))
                .contains("typeGood>ありがとう")
        );
        let _ = source.grade(card.ticket, Rating::Easy, 2000)?;

        let archive = dir.path().join("backup.colpkg");
        source.export_colpkg(&archive, true, false)?;
        let dest = dir.path().join("restored");
        let mut restored = StudySession::restore_package(&archive, &dest)?;
        assert_ne!(restored.path(), source_path);
        assert_eq!(restored.refresh()?.counts.new, 0);
        assert!(source_path.is_file());
        Ok(())
    }

    #[test]
    #[ignore = "synthetic release performance probe"]
    fn profile_ten_thousand_cards() -> Result<()> {
        use anki::notes::AddNoteRequest;
        use std::time::Instant;

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("probe.anki2");
        let mut session = StudySession::open(&path, true, false)?;
        let basic = session.col_mut().get_notetype_by_name("Basic")?.unwrap();
        let deck = session.col_mut().get_current_deck()?.id;
        let mut requests = Vec::with_capacity(10_000);
        for index in 0..10_000 {
            let mut note = Note::new(&basic);
            note.set_field(0, format!("Question {index}"))?;
            note.set_field(1, format!("Answer {index}"))?;
            requests.push(AddNoteRequest {
                deck_id: deck,
                note,
            });
        }
        let _ = session.col_mut().add_notes(&mut requests)?;
        drop(requests);
        drop(session);

        let start = Instant::now();
        let mut session = StudySession::open(&path, false, false)?;
        let mut view = session.refresh()?;
        let first = start.elapsed();
        let mut times = Vec::new();
        for _ in 0..16 {
            let card = view.card.take().context("Expected a new card")?;
            assert!(matches!(card.presentation, Presentation::Native(_)));
            let start = Instant::now();
            view = session.grade(card.ticket, Rating::Easy, 1000)?;
            times.push(start.elapsed());
        }
        times.sort_unstable();
        eprintln!(
            "10,000 cards: open + first view {first:.2?}, median grade + next view {:.2?}",
            times[times.len() / 2]
        );
        Ok(())
    }

    #[test]
    fn authors_browses_and_updates_native_cards() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("author.anki2");
        let mut session = StudySession::open(&path, true, false)?;
        let view = session.create_deck("Travel::Trains")?;
        let deck = view
            .decks
            .iter()
            .find(|deck| deck.name == "Trains")
            .unwrap()
            .id;
        let _ = session.rename_deck(deck, "Travel::Rail")?;
        let model = session
            .note_types()?
            .into_iter()
            .find(|model| model.name == "Basic")
            .unwrap();
        let _ = session.create_note(
            deck,
            model.id,
            vec!["<b>Train</b><br>Station".into(), "Gare".into()],
            "testtag".into(),
        )?;
        let cards = session.browse("deck:Travel::Rail tag:testtag", BrowseMode::Cards, 0)?;
        let notes = session.browse("tag:testtag", BrowseMode::Notes, 0)?;
        assert_eq!(cards.total, 1);
        assert_eq!(notes.total, 1);
        let id = notes.rows[0].note_id;
        let draft = session.note_draft(id)?;
        assert_eq!(draft.fields[1], "Gare");
        let _ = session.edit_note(
            id,
            draft.model.id,
            vec![draft.fields[0].clone(), "La gare".into()],
            draft.tags,
        )?;
        let review = session.select(deck)?.card.unwrap();
        let Presentation::Native(card) = review.presentation else {
            panic!("expected native formatting")
        };
        assert_eq!(card.front.text, "Train\nStation");
        assert_eq!(card.back.text, "La gare");
        assert_eq!(card.front.spans.len(), 1);
        assert_eq!(session.stats("")?.today.unwrap().answer_count, 0);
        Ok(())
    }

    #[test]
    fn imports_upstream_apkg_with_media_and_web_template() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut source = StudySession::open(&dir.path().join("source.anki2"), true, true)?;
        let mut archive_model = source
            .col_mut()
            .get_notetype_by_name("Basic")?
            .unwrap()
            .as_ref()
            .clone();
        archive_model.id = Default::default();
        archive_model.name = "Tempo media round trip".into();
        archive_model.config.css = ".card { background: #ffe; }".into();
        let _ = source.col_mut().add_notetype(&mut archive_model, false)?;
        let media = source.col().media()?.add_file(
            "tempo-test.svg",
            b"<svg xmlns='http://www.w3.org/2000/svg'/>",
        )?;
        let deck = source
            .col_mut()
            .get_or_create_normal_deck("Imported Media")?
            .id;
        let mut note = Note::new(&archive_model);
        note.set_field(
            0,
            format!("<img src=\"{media}\"><script>window.tempoTest = true;</script>"),
        )?;
        note.set_field(1, "Imported answer")?;
        let _ = source.col_mut().add_note(&mut note, deck)?;

        let package = dir.path().join("sample.apkg");
        source.export_apkg(&package, "deck:\"Imported Media\"", true, true, true)?;
        let mut target = StudySession::open(&dir.path().join("target.anki2"), true, false)?;
        assert!(target.refresh()?.is_empty_collection());
        let imported = target.import(&package)?;
        assert!(!imported.is_empty_collection());
        assert_eq!(imported.name, "Imported Media");
        assert!(imported.media.join("tempo-test.svg").is_file());
        let Presentation::Web(web) = imported.card.unwrap().presentation else {
            panic!("media template requires WebView");
        };
        assert!(
            web.document(false, None)
                .contains("window.tempoTest = true")
        );
        assert!(
            web.document(true, None).contains("Imported answer")
        );
        Ok(())
    }

    #[test]
    fn multi_op_undo_and_redo_work_across_ops() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("undo.anki2");
        let mut session = StudySession::open(&path, true, false)?;
        let initial = session.refresh()?;
        assert!(!initial.can_undo);
        assert!(!initial.can_redo);
        assert!(initial.undo_label.is_none());

        let created = session.create_deck("Deck A")?;
        let deck_id = created.decks.iter().find(|d| d.name == "Deck A").unwrap().id;
        let renamed = session.rename_deck(deck_id, "Deck B")?;
        assert!(renamed.can_undo);
        assert!(renamed.undo_label.is_some());
        assert!(renamed.decks.iter().any(|d| d.name == "Deck B"));

        let undone = session.undo()?;
        assert!(undone.can_redo);
        assert!(undone.redo_label.is_some());
        assert!(undone.decks.iter().any(|d| d.name == "Deck A"));
        assert!(!undone.decks.iter().any(|d| d.name == "Deck B"));

        let redone = session.redo()?;
        assert!(redone.decks.iter().any(|d| d.name == "Deck B"));
        assert!(!redone.can_redo);

        let model = session
            .note_types()?
            .into_iter()
            .find(|m| m.name == "Basic")
            .unwrap();
        let added = session.create_note(
            deck_id,
            model.id,
            vec!["Front".into(), "Back".into()],
            "".into(),
        )?;
        assert!(added.can_undo);
        let undone_note = session.undo()?;
        assert_eq!(undone_note.counts.new, 0);
        let redone_note = session.redo()?;
        let card = session.select(deck_id)?.card.unwrap();
        let _ = redone_note;
        let graded = session.grade(card.ticket, Rating::Good, 1200)?;
        assert_eq!(graded.completed, 1);
        let undone_grade = session.undo()?;
        assert_eq!(undone_grade.completed, 0);
        let redone_grade = session.redo()?;
        assert_eq!(redone_grade.completed, 1);
        Ok(())
    }

    #[test]
    fn card_actions_bury_suspend_flag_mark_move_forget_due_and_info() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("actions.anki2");
        let mut session = StudySession::open(&path, true, false)?;
        let deck_a = session
            .create_deck("Alpha")?
            .decks
            .iter()
            .find(|d| d.name == "Alpha")
            .unwrap()
            .id;
        let deck_b = session
            .create_deck("Beta")?
            .decks
            .iter()
            .find(|d| d.name == "Beta")
            .unwrap()
            .id;
        let model = session
            .note_types()?
            .into_iter()
            .find(|m| m.name == "Basic")
            .unwrap();
        let _ = session.create_note(
            deck_a,
            model.id,
            vec!["Q1".into(), "A1".into()],
            "tag1".into(),
        )?;
        let _ = session.create_note(
            deck_a,
            model.id,
            vec!["Q2".into(), "A2".into()],
            "tag2".into(),
        )?;

        let page = session.browse("", BrowseMode::Cards, 0)?;
        assert_eq!(page.total, 2);
        let cid1 = page.rows[0].key;
        let nid1 = page.rows[0].note_id;
        let cid2 = page.rows[1].key;

        // Flag & Mark
        let _ = session.set_user_flag(&[cid1], 3)?;
        let _ = session.toggle_mark(&[nid1])?;
        let page = session.browse("", BrowseMode::Cards, 0)?;
        assert_eq!(page.rows[0].flag, 3);
        assert!(page.rows[0].tags.contains("marked"));

        // Toggle mark off
        let _ = session.toggle_mark(&[nid1])?;
        let page = session.browse("", BrowseMode::Cards, 0)?;
        assert!(!page.rows[0].tags.contains("marked"));

        // Bury & Unbury
        let _ = session.bury_cards(&[cid1])?;
        let page = session.browse("", BrowseMode::Cards, 0)?;
        assert!(page.rows[0].buried);
        let _ = session.unsuspend_cards(&[cid1])?;
        let page = session.browse("", BrowseMode::Cards, 0)?;
        assert!(!page.rows[0].buried);

        // Suspend notes & unsuspend
        let _ = session.suspend_notes(&[nid1])?;
        let page = session.browse("", BrowseMode::Cards, 0)?;
        assert!(page.rows[0].suspended);
        let _ = session.unsuspend_cards(&[cid1])?;

        // Move deck, set due date, grade, card_info, forget
        let _ = session.set_deck(&[cid1], deck_b)?;
        let page = session.browse("deck:Beta", BrowseMode::Cards, 0)?;
        assert_eq!(page.total, 1);
        assert_eq!(page.rows[0].deck_name, "Beta");

        let _ = session.set_due_date(&[cid1], "5!")?;
        let info = session.card_info(cid1)?;
        assert_eq!(info.card_id, cid1);
        assert_eq!(info.deck, "Beta");

        let _ = session.forget_cards(&[cid1], true, true)?;
        let page = session.browse("deck:Beta", BrowseMode::Cards, 0)?;
        assert_eq!(page.rows[0].state, BrowseCardState::New);

        // Remove note 2
        let _ = session.remove_notes(&[page.rows[0].note_id])?;
        let remaining = session.browse("", BrowseMode::Cards, 0)?;
        assert_eq!(remaining.total, 1);
        assert_eq!(remaining.rows[0].key, cid2);
        Ok(())
    }

    #[test]
    fn deck_delete_description_options_presets_and_filtered() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("decks.anki2");
        let mut session = StudySession::open(&path, true, false)?;
        let deck_id = session
            .create_deck("Parent::Child")?
            .decks
            .iter()
            .find(|d| d.name == "Child")
            .unwrap()
            .id;

        let _ = session.set_deck_description(deck_id, "Child notes")?;
        assert_eq!(session.get_deck_description(deck_id)?, "Child notes");

        let mut opts = session.get_deck_config(deck_id)?;
        opts.new_per_day = 42;
        opts.reviews_per_day = 150;
        opts.fsrs_enabled = true;
        opts.desired_retention = 0.88;
        let _ = session.update_deck_config(deck_id, opts)?;
        let updated_opts = session.get_deck_config(deck_id)?;
        assert_eq!(updated_opts.new_per_day, 42);
        assert_eq!(updated_opts.reviews_per_day, 150);
        assert!(updated_opts.fsrs_enabled);
        assert!((updated_opts.desired_retention - 0.88).abs() < 1e-4);

        let preset = session.create_preset("Custom Preset", None)?;
        session.rename_preset(preset.id, "Renamed Preset")?;
        assert!(session.list_presets()?.iter().any(|p| p.name == "Renamed Preset"));
        let _ = session.assign_preset(deck_id, preset.id)?;
        assert_eq!(session.get_deck_config(deck_id)?.preset_id, preset.id);

        let model = session
            .note_types()?
            .into_iter()
            .find(|m| m.name == "Basic")
            .unwrap();
        let _ = session.create_note(
            deck_id,
            model.id,
            vec!["Filtered Q".into(), "Filtered A".into()],
            "cram".into(),
        )?;

        let (fid, _) = session.create_filtered_deck(FilteredDeckConfig {
            name: "Cram Session".into(),
            search: "tag:cram".into(),
            limit: 10,
            order: 0,
            reschedule: false,
            second_search: None,
        })?;
        let view = session.select(fid)?;
        assert_eq!(view.counts.total(), 1);
        let emptied = session.empty_filtered_deck(fid)?;
        assert_eq!(emptied.counts.total(), 0);
        let rebuilt = session.rebuild_filtered_deck(fid)?;
        assert_eq!(rebuilt.counts.total(), 1);

        let _ = session.delete_deck(fid)?;
        let parent_id = session
            .refresh()?
            .decks
            .iter()
            .find(|d| d.name == "Parent")
            .unwrap()
            .id;
        let after_del = session.delete_deck(parent_id)?;
        assert!(!after_del.decks.iter().any(|d| d.id == deck_id));
        Ok(())
    }

    #[test]
    fn empty_field_zero_edit_notetype_change_media_and_export() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("crud.anki2");
        let mut session = StudySession::open(&path, true, false)?;
        let deck_id = session
            .create_deck("CRUD")?
            .decks
            .iter()
            .find(|d| d.name == "CRUD")
            .unwrap()
            .id;
        let models = session.note_types()?;
        let basic = models.iter().find(|m| m.name == "Basic").unwrap().clone();
        let reversed = models
            .iter()
            .find(|m| m.name == "Basic (and reversed card)")
            .unwrap()
            .clone();

        // Create with empty field 0, non-empty field 1
        let _ = session.create_note(
            deck_id,
            basic.id,
            vec!["".into(), "Back only".into()],
            "emptyfront".into(),
        )?;
        let page = session.browse_sorted("tag:emptyfront", BrowseMode::Notes, SortMode::NoOrder, 0)?;
        assert_eq!(page.total, 1);
        let nid = page.rows[0].note_id;

        // Edit and change notetype to Basic (and reversed card)
        let _ = session.edit_note(
            nid,
            reversed.id,
            vec!["".into(), "Updated back".into()],
            "emptyfront".into(),
        )?;
        let cards = session.browse("tag:emptyfront", BrowseMode::Cards, 0)?;
        assert_eq!(cards.total, 2);

        // Media add, unused_media, trash_media
        let media_src = dir.path().join("unused.txt");
        std::fs::write(&media_src, b"hello")?;
        let stored = session.add_media_file(&media_src)?;
        let unused = session.unused_media()?;
        assert!(unused.contains(&stored));
        session.trash_media(std::slice::from_ref(&stored))?;
        assert!(!session.unused_media()?.contains(&stored));

        // Export .apkg & .colpkg
        let apkg = dir.path().join("out.apkg");
        let colpkg = dir.path().join("out.colpkg");
        session.export_apkg(&apkg, "", true, true, true)?;
        session.export_colpkg(&colpkg, true, false)?;
        assert!(apkg.is_file());
        assert!(colpkg.is_file());

        // Stats summary & sync_auth persistence
        let summary = session.stats_summary("", 7)?;
        assert_eq!(summary.days, 7);
        assert_eq!(summary.card_counts_new, 2);

        let auth = anki::sync::login::SyncAuth {
            hkey: "test-hkey".into(),
            endpoint: None,
            io_timeout_secs: Some(30),
        };
        save_sync_auth(&sync_auth_path(&path), &auth)?;
        drop(session);
        let mut reopened = StudySession::open(&path, false, false)?;
        assert!(reopened.is_signed_in());
        reopened.logout_sync()?;
        assert!(!reopened.is_signed_in());
        Ok(())
    }

    #[test]
    fn custom_study_deck_options_bulk_browse_maintenance_and_prefetch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("parity.anki2");
        let mut session = StudySession::open(&path, true, false)?;
        let deck_id = session
            .create_deck("Parity")?
            .decks
            .iter()
            .find(|d| d.name == "Parity")
            .unwrap()
            .id;
        let models = session.note_types()?;
        let basic = models.iter().find(|m| m.name == "Basic").unwrap().clone();
        let reversed = models
            .iter()
            .find(|m| m.name == "Basic (and reversed card)")
            .unwrap()
            .clone();

        for i in 0..3 {
            let _ = session.create_note(
                deck_id,
                basic.id,
                vec![format!("Front {i}"), format!("Back {i}")],
                "alpha".into(),
            )?;
        }

        // Prefetch next card and verify advancing to it works seamlessly
        let first_view = session.select(deck_id)?;
        let first_card = first_view.card.unwrap();
        session.prefetch_next();
        assert!(session.prefetched.is_some());
        let second_view = session.grade(first_card.ticket, Rating::Good, 1000)?;
        let second_card = second_view.card.unwrap();
        assert_ne!(second_card.card_id, first_card.card_id);

        // Expanded DeckOptions round-trip
        let mut opts = session.get_deck_config(deck_id)?;
        opts.bury_new = true;
        opts.bury_reviews = true;
        opts.bury_interday = true;
        opts.max_interval = 3650;
        opts.starting_ease = 2.6;
        opts.leech_threshold = 6;
        opts.leech_action = 1;
        opts.new_gather_order = 1;
        opts.new_sort_order = 1;
        opts.review_sort_order = 2;
        opts.timer_limit = 90;
        opts.show_timer = true;
        opts.fsrs_reschedule = false;
        let _ = session.update_deck_config(deck_id, opts)?;
        let reloaded = session.get_deck_config(deck_id)?;
        assert!(reloaded.bury_new);
        assert!(reloaded.bury_reviews);
        assert!(reloaded.bury_interday);
        assert_eq!(reloaded.max_interval, 3650);
        assert!((reloaded.starting_ease - 2.6).abs() < 0.01);
        assert_eq!(reloaded.leech_threshold, 6);
        assert_eq!(reloaded.leech_action, 1);
        assert_eq!(reloaded.timer_limit, 90);
        assert!(reloaded.show_timer);

        // Browse bulk methods: add_tags, remove_tags, all_tags, find_and_replace, reposition_cards, change_notetype_bulk, export_selected_apkg
        let notes_page = session.browse("deck:Parity", BrowseMode::Notes, 0)?;
        let note_ids: Vec<i64> = notes_page.rows.iter().map(|r| r.note_id).collect();
        assert_eq!(note_ids.len(), 3);
        let _ = session.add_tags(&note_ids, "beta gamma")?;
        let tags = session.all_tags()?;
        assert!(tags.iter().any(|t| t == "beta"));
        assert!(tags.iter().any(|t| t == "gamma"));
        let _ = session.remove_tags(&note_ids[..1], "gamma")?;
        let _ = session.find_and_replace(&note_ids, "Front", "Prompt", Some("Front".into()))?;
        let after_replace = session.browse("deck:Parity", BrowseMode::Notes, 0)?;
        assert!(after_replace.rows.iter().all(|r| r.title.starts_with("Prompt")));

        let cards_page = session.browse("deck:Parity", BrowseMode::Cards, 0)?;
        let card_ids: Vec<i64> = cards_page.rows.iter().map(|r| r.key).collect();
        let _ = session.reposition_cards(&card_ids, 100, 5, false, false)?;
        let selected_apkg = dir.path().join("selected.apkg");
        session.export_selected_apkg(&selected_apkg, &card_ids[..2], true, false, false)?;
        assert!(selected_apkg.is_file());

        let _ = session.change_notetype_bulk(&note_ids[..1], reversed.id)?;
        let cards_after_nt = session.browse("deck:Parity", BrowseMode::Cards, 0)?;
        assert_eq!(cards_after_nt.total, 4);

        // Custom study presets
        let custom_view = session.custom_study(deck_id, CustomStudyPreset::IncreaseNewLimit(5))?;
        assert!(custom_view.message.is_some());
        let _ = session.custom_study(
            deck_id,
            CustomStudyPreset::StudyByTag {
                kind: CustomStudyCramKind::All,
                limit: 10,
                include_tags: vec!["beta".into()],
                exclude_tags: vec![],
            },
        )?;

        // Stats and summary + expanded fields
        let (graphs, summary) = session.stats_and_summary("", 30)?;
        assert_eq!(summary.days, 30);
        assert!(graphs.today.is_some());
        assert!(!summary.added_by_day.is_empty());
        assert!(!summary.calendar.is_empty());
        assert!(!summary.time_by_day.is_empty());

        // Maintenance: check_database and create_backup
        let problems = session.check_database()?;
        assert!(problems.is_empty());
        let backups = dir.path().join("backups");
        let created = session.create_backup(&backups, true)?;
        assert!(created);
        assert!(std::fs::read_dir(&backups)?.count() >= 1);
        Ok(())
    }
}
