use super::*;
use anki::browser_table::Column;
use anki_proto::stats::GraphsResponse;
use gpui::{
    Animation, AnimationExt, Entity, FontStyle, HighlightStyle, StrikethroughStyle, StyledImage,
    StyledText, UnderlineStyle, img,
};
use std::collections::HashSet;
use std::path::Path;
use std::process::{Child, Command};
use tempo_review::presentation::{Align, NativeCard, NativeFace};
use tempo_review::study::{
    BrowseCardState, BrowseMode, BrowsePage, CardInfo, CustomStudyCramKind, CustomStudyPreset,
    DeckOptions, DeckPreset, FilteredDeckConfig, NoteDraft, NoteTypeChoice, SortMode, StatsSummary,
    StudySession,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Screen {
    #[default]
    Decks,
    Overview,
    Review,
    Add,
    Browse,
    Stats,
    Sync,
    Preferences,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum BrowseSortColumn {
    #[default]
    None,
    SortField,
    Deck,
    Tags,
    Interval,
}

impl BrowseSortColumn {
    fn to_sort_mode(self, reverse: bool) -> SortMode {
        match self {
            Self::None => SortMode::NoOrder,
            Self::SortField => SortMode::Builtin {
                column: Column::SortField,
                reverse,
            },
            Self::Deck => SortMode::Builtin {
                column: Column::Deck,
                reverse,
            },
            Self::Tags => SortMode::Builtin {
                column: Column::Tags,
                reverse,
            },
            Self::Interval => SortMode::Builtin {
                column: Column::Interval,
                reverse,
            },
        }
    }
}

struct DeckOptionsState {
    deck_id: i64,
    options: DeckOptions,
    presets: Vec<DeckPreset>,
    tab: usize,
    new_per_day: Entity<TextInput>,
    reviews_per_day: Entity<TextInput>,
    learn_steps: Entity<TextInput>,
    relearn_steps: Entity<TextInput>,
    desired_retention: Entity<TextInput>,
    fsrs_params: Entity<TextInput>,
    preset_name: Entity<TextInput>,
    max_interval: Entity<TextInput>,
    starting_ease: Entity<TextInput>,
    leech_threshold: Entity<TextInput>,
    timer_limit: Entity<TextInput>,
    validation_error: Option<String>,
}

struct FilteredModalState {
    editing_id: Option<i64>,
    name: Entity<TextInput>,
    search: Entity<TextInput>,
    limit: Entity<TextInput>,
    order: i32,
    reschedule: bool,
    validation_error: Option<String>,
}

struct CustomStudyModalState {
    deck_id: i64,
    deck_name: String,
    preset_idx: usize,
    amount: Entity<TextInput>,
    tags: Entity<TextInput>,
    cram_kind: CustomStudyCramKind,
}

struct BulkTagsModalState {
    note_ids: Vec<i64>,
    is_remove: bool,
    tags: Entity<TextInput>,
}

struct RepositionModalState {
    card_ids: Vec<i64>,
    start: Entity<TextInput>,
    step: Entity<TextInput>,
    randomize: bool,
    shift: bool,
    validation_error: Option<String>,
}

struct FindReplaceModalState {
    note_ids: Vec<i64>,
    search: Entity<TextInput>,
    replace: Entity<TextInput>,
    field: Entity<TextInput>,
}

struct ChangeNotetypeModalState {
    note_ids: Vec<i64>,
    selected_id: Option<i64>,
}

#[derive(Clone)]
struct CachedNativeFace {
    text: SharedString,
    highlights: Vec<(std::ops::Range<usize>, HighlightStyle)>,
    image: Option<PathBuf>,
}

struct CachedNativeCard {
    ticket: u64,
    dark: bool,
    front: CachedNativeFace,
    back: CachedNativeFace,
}

pub(super) struct Prefs {
    pub(super) autoplay: bool,
    pub(super) mcp_enabled: bool,
    pub(super) mcp_port: u16,
}

pub(super) fn load_prefs(folder: &Path) -> Prefs {
    let path = folder.join("prefs.json");
    let parsed = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
    let autoplay = parsed
        .as_ref()
        .and_then(|v| v.get("autoplay").and_then(|b| b.as_bool()))
        .unwrap_or(true);
    let mcp_enabled = parsed
        .as_ref()
        .and_then(|v| v.get("mcp_enabled").and_then(|b| b.as_bool()))
        .unwrap_or(true);
    let pref_port = parsed
        .as_ref()
        .and_then(|v| v.get("mcp_port").and_then(|n| n.as_u64()))
        .and_then(|n| u16::try_from(n).ok());
    Prefs {
        autoplay,
        mcp_enabled,
        mcp_port: crate::mcp_server::resolve_mcp_port(pref_port),
    }
}

pub(super) fn save_prefs(folder: &Path, prefs: &Prefs) {
    let _ = std::fs::create_dir_all(folder);
    let path = folder.join("prefs.json");
    let json = serde_json::json!({
        "autoplay": prefs.autoplay,
        "mcp_enabled": prefs.mcp_enabled,
        "mcp_port": prefs.mcp_port,
    });
    let _ = std::fs::write(path, json.to_string());
}

pub(super) struct Desktop {
    pub(super) screen: Screen,
    pub(super) prev_screen: Screen,
    theme: Theme,
    sync_email: Entity<TextInput>,
    sync_password: Entity<TextInput>,
    sync_media: bool,
    pub(super) sync_signed_in: bool,
    pub(super) full_sync_prompt: bool,
    folder: PathBuf,
    today: Option<String>,
    stats: Option<GraphsResponse>,
    stats_summary: Option<StatsSummary>,
    stats_days: u32,
    stats_query: String,
    add_deck: i64,
    add_deck_open: bool,
    add_model_open: bool,
    models: Vec<NoteTypeChoice>,
    model: Option<NoteTypeChoice>,
    fields: Vec<Entity<TextInput>>,
    tags: Entity<TextInput>,
    query: Entity<TextInput>,
    mode: BrowseMode,
    sort_col: BrowseSortColumn,
    sort_rev: bool,
    pub(super) offset: usize,
    results: Option<BrowsePage>,
    browse_row_cache: Vec<(String, String)>,
    note: Option<i64>,
    selected_cards: HashSet<i64>,
    selected_notes: HashSet<i64>,
    browse_deck_picker: bool,
    browse_sidebar_decks: bool,
    browse_sidebar_flags: bool,
    browse_sidebar_models: bool,
    browse_sidebar_tags: bool,
    all_tags: Vec<String>,
    deck_form: Option<(Option<i64>, Entity<TextInput>)>,
    deck_menu: Option<(i64, String, bool)>,
    deck_options: Option<DeckOptionsState>,
    deck_desc: Option<(i64, Entity<TextInput>)>,
    confirm_delete_deck: Option<i64>,
    filtered_modal: Option<FilteredModalState>,
    custom_study_modal: Option<CustomStudyModalState>,
    bulk_tags_modal: Option<BulkTagsModalState>,
    reposition_modal: Option<RepositionModalState>,
    find_replace_modal: Option<FindReplaceModalState>,
    change_notetype_modal: Option<ChangeNotetypeModalState>,
    browse_preview: Option<(String, String)>,
    card_info: Option<CardInfo>,
    pub(super) review_edit: bool,
    flag_menu: bool,
    review_more_open: bool,
    set_due_modal: Option<(Vec<i64>, Entity<TextInput>)>,
    unused_media: Option<Vec<String>>,
    db_check_result: Option<Vec<String>>,
    backup_status: Option<String>,
    autoplay: bool,
    pub(super) mcp_enabled: bool,
    pub(super) mcp_port: u16,
    mcp_copied: Option<&'static str>,
    audio: Option<Child>,
    collapsed: HashSet<i64>,
    expand_epoch: u64,
    deck_rows: Vec<usize>,
    deck_snapshot: Option<std::sync::Arc<[tempo_review::study::Deck]>>,
    cached_deck_filters: Vec<(String, String)>,
    cached_deck_filters_snapshot: Option<std::sync::Arc<[tempo_review::study::Deck]>>,
    cached_native_card: Option<CachedNativeCard>,
    pub(super) pending_deck: Option<i64>,
    query_revision: u64,
    applied_query: String,
    edit_revision: u64,
    closing_modal: Option<(String, Instant)>,
    stats_pill_spring: motion::SpringValue,
    pref_theme_spring: motion::SpringValue,
    study_progress_spring: motion::SpringValue,
    last_selection_bg: Option<gpui::Hsla>,
}

impl Desktop {
    pub(super) fn new(theme: Theme, folder: PathBuf, cx: &mut App) -> Self {
        let prefs = load_prefs(&folder);
        let theme_idx = Theme::ALL.iter().position(|t| *t == theme).unwrap_or(0) as f32;
        Self {
            screen: Screen::Decks,
            prev_screen: Screen::Decks,
            theme,
            sync_email: cx.new(|cx| TextInput::new(String::new(), "Email", cx)),
            sync_password: cx.new(|cx| TextInput::secure("Password", cx)),
            sync_media: true,
            sync_signed_in: false,
            full_sync_prompt: false,
            folder,
            today: None,
            stats: None,
            stats_summary: None,
            stats_days: 30,
            stats_query: String::new(),
            add_deck: 1,
            add_deck_open: false,
            add_model_open: false,
            model: None,
            models: vec![],
            fields: vec![],
            tags: cx.new(|cx| TextInput::new(String::new(), "Tags separated by spaces", cx)),
            query: cx.new(|cx| {
                TextInput::new(String::new(), "Search cards or use deck:, tag:, is:due", cx)
            }),
            mode: BrowseMode::Cards,
            sort_col: BrowseSortColumn::None,
            sort_rev: false,
            offset: 0,
            results: None,
            browse_row_cache: vec![],
            note: None,
            selected_cards: HashSet::new(),
            selected_notes: HashSet::new(),
            browse_deck_picker: false,
            browse_sidebar_decks: false,
            browse_sidebar_flags: false,
            browse_sidebar_models: false,
            browse_sidebar_tags: false,
            all_tags: vec![],
            deck_form: None,
            deck_menu: None,
            deck_options: None,
            deck_desc: None,
            confirm_delete_deck: None,
            filtered_modal: None,
            custom_study_modal: None,
            bulk_tags_modal: None,
            reposition_modal: None,
            find_replace_modal: None,
            change_notetype_modal: None,
            browse_preview: None,
            card_info: None,
            review_edit: false,
            flag_menu: false,
            review_more_open: false,
            set_due_modal: None,
            unused_media: None,
            db_check_result: None,
            backup_status: None,
            autoplay: prefs.autoplay,
            mcp_enabled: prefs.mcp_enabled,
            mcp_port: prefs.mcp_port,
            mcp_copied: None,
            audio: None,
            collapsed: Default::default(),
            expand_epoch: 0,
            deck_rows: vec![],
            deck_snapshot: None,
            cached_deck_filters: vec![],
            cached_deck_filters_snapshot: None,
            cached_native_card: None,
            pending_deck: None,
            query_revision: 0,
            applied_query: String::new(),
            edit_revision: 0,
            closing_modal: None,
            stats_pill_spring: motion::SpringValue::new(0.0),
            pref_theme_spring: motion::SpringValue::new(theme_idx),
            study_progress_spring: motion::SpringValue::new(0.0),
            last_selection_bg: None,
        }
    }

    pub(super) fn reset_collection(&mut self) {
        self.stop_audio();
        self.prev_screen = self.screen;
        self.screen = Screen::Decks;
        self.today = None;
        self.stats = None;
        self.stats_summary = None;
        self.stats_query.clear();
        self.note = None;
        self.results = None;
        self.browse_row_cache.clear();
        self.selected_cards.clear();
        self.selected_notes.clear();
        self.browse_deck_picker = false;
        self.all_tags.clear();
        self.models.clear();
        self.fields.clear();
        self.model = None;
        self.add_deck_open = false;
        self.add_model_open = false;
        self.deck_form = None;
        self.deck_menu = None;
        self.deck_options = None;
        self.deck_desc = None;
        self.confirm_delete_deck = None;
        self.filtered_modal = None;
        self.custom_study_modal = None;
        self.bulk_tags_modal = None;
        self.reposition_modal = None;
        self.find_replace_modal = None;
        self.change_notetype_modal = None;
        self.browse_preview = None;
        self.card_info = None;
        self.review_edit = false;
        self.flag_menu = false;
        self.review_more_open = false;
        self.set_due_modal = None;
        self.unused_media = None;
        self.db_check_result = None;
        self.backup_status = None;
        self.full_sync_prompt = false;
        self.collapsed.clear();
        self.deck_snapshot = None;
        self.deck_rows.clear();
        self.cached_deck_filters.clear();
        self.cached_deck_filters_snapshot = None;
        self.cached_native_card = None;
        self.pending_deck = None;
        self.closing_modal = None;
        self.query_revision = self.query_revision.wrapping_add(1);
        self.edit_revision = self.edit_revision.wrapping_add(1);
    }

    pub(super) fn stop_audio(&mut self) {
        if let Some(mut child) = self.audio.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub(super) fn play_sound(&mut self, media: &Path, filename: &str) {
        self.stop_audio();
        let path = media.join(filename);
        if let Ok(child) = Command::new("afplay").arg(&path).spawn() {
            self.audio = Some(child);
        }
    }

    pub(super) fn has_active_modal(&self) -> bool {
        self.set_due_modal.is_some()
            || self.card_info.is_some()
            || self.deck_options.is_some()
            || self.deck_desc.is_some()
            || self.filtered_modal.is_some()
            || self.custom_study_modal.is_some()
            || self.bulk_tags_modal.is_some()
            || self.reposition_modal.is_some()
            || self.find_replace_modal.is_some()
            || self.change_notetype_modal.is_some()
            || self.browse_preview.is_some()
            || self.deck_menu.is_some()
            || self.review_edit
            || self.flag_menu
            || self.review_more_open
    }

    pub(super) fn close_active_modal(&mut self) -> bool {
        let closed_title: Option<String> = if self.set_due_modal.take().is_some() {
            Some("Set Due Date".into())
        } else if self.card_info.take().is_some() {
            Some("Card Info".into())
        } else if self.deck_options.take().is_some() {
            Some("Deck Options".into())
        } else if self.deck_desc.take().is_some() {
            Some("Deck Description".into())
        } else if self.filtered_modal.take().is_some() {
            Some("Filtered Deck".into())
        } else if self.custom_study_modal.take().is_some() {
            Some("Custom Study".into())
        } else if self.bulk_tags_modal.take().is_some() {
            Some("Tags".into())
        } else if self.reposition_modal.take().is_some() {
            Some("Reposition".into())
        } else if self.find_replace_modal.take().is_some() {
            Some("Find & Replace".into())
        } else if self.change_notetype_modal.take().is_some() {
            Some("Change Note Type".into())
        } else if self.browse_preview.take().is_some() {
            Some("Card Preview".into())
        } else if self.deck_menu.take().is_some() {
            self.confirm_delete_deck = None;
            None
        } else if self.review_edit {
            self.review_edit = false;
            Some("Edit Note".into())
        } else if self.flag_menu {
            self.flag_menu = false;
            None
        } else if self.review_more_open {
            self.review_more_open = false;
            None
        } else {
            return false;
        };
        if let Some(title) = closed_title {
            self.closing_modal = Some((title, Instant::now()));
        }
        true
    }

    pub(super) fn any_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.sync_email.read(cx).is_focused(window)
            || self.sync_password.read(cx).is_focused(window)
            || self.tags.read(cx).is_focused(window)
            || self.query.read(cx).is_focused(window)
            || self.fields.iter().any(|f| f.read(cx).is_focused(window))
            || self
                .deck_form
                .as_ref()
                .is_some_and(|(_, input)| input.read(cx).is_focused(window))
            || self
                .deck_desc
                .as_ref()
                .is_some_and(|(_, input)| input.read(cx).is_focused(window))
            || self
                .set_due_modal
                .as_ref()
                .is_some_and(|(_, input)| input.read(cx).is_focused(window))
            || self.deck_options.as_ref().is_some_and(|opts| {
                opts.new_per_day.read(cx).is_focused(window)
                    || opts.reviews_per_day.read(cx).is_focused(window)
                    || opts.learn_steps.read(cx).is_focused(window)
                    || opts.relearn_steps.read(cx).is_focused(window)
                    || opts.desired_retention.read(cx).is_focused(window)
                    || opts.fsrs_params.read(cx).is_focused(window)
                    || opts.preset_name.read(cx).is_focused(window)
                    || opts.max_interval.read(cx).is_focused(window)
                    || opts.starting_ease.read(cx).is_focused(window)
                    || opts.leech_threshold.read(cx).is_focused(window)
                    || opts.timer_limit.read(cx).is_focused(window)
            })
            || self.filtered_modal.as_ref().is_some_and(|fm| {
                fm.name.read(cx).is_focused(window)
                    || fm.search.read(cx).is_focused(window)
                    || fm.limit.read(cx).is_focused(window)
            })
            || self.custom_study_modal.as_ref().is_some_and(|cs| {
                cs.amount.read(cx).is_focused(window) || cs.tags.read(cx).is_focused(window)
            })
            || self
                .bulk_tags_modal
                .as_ref()
                .is_some_and(|bt| bt.tags.read(cx).is_focused(window))
            || self.reposition_modal.as_ref().is_some_and(|rp| {
                rp.start.read(cx).is_focused(window) || rp.step.read(cx).is_focused(window)
            })
            || self.find_replace_modal.as_ref().is_some_and(|fr| {
                fr.search.read(cx).is_focused(window)
                    || fr.replace.read(cx).is_focused(window)
                    || fr.field.read(cx).is_focused(window)
            })
    }

    pub(super) fn focus_query(&self, window: &mut Window, cx: &App) {
        self.query.read(cx).focus(window);
    }

    pub(super) fn is_query_focused(&self, window: &Window, cx: &App) -> bool {
        self.query.read(cx).is_focused(window)
    }

    pub(super) fn has_deck_form(&self) -> bool {
        self.deck_form.is_some()
    }

    pub(super) fn has_note(&self) -> bool {
        self.note.is_some()
    }

    pub(super) fn focus_next_field(
        &self,
        backward: bool,
        window: &mut Window,
        cx: &App,
    ) -> bool {
        let mut inputs: Vec<&Entity<TextInput>> = Vec::new();
        if let Some(opts) = &self.deck_options {
            match opts.tab {
                0 => {
                    inputs.push(&opts.preset_name);
                    inputs.push(&opts.new_per_day);
                    inputs.push(&opts.reviews_per_day);
                    inputs.push(&opts.learn_steps);
                    inputs.push(&opts.relearn_steps);
                }
                1 => {
                    inputs.push(&opts.desired_retention);
                    inputs.push(&opts.fsrs_params);
                }
                _ => {
                    inputs.push(&opts.max_interval);
                    inputs.push(&opts.starting_ease);
                    inputs.push(&opts.leech_threshold);
                    inputs.push(&opts.timer_limit);
                }
            }
        } else if let Some(fm) = &self.filtered_modal {
            inputs.push(&fm.name);
            inputs.push(&fm.search);
            inputs.push(&fm.limit);
        } else if let Some(fr) = &self.find_replace_modal {
            inputs.push(&fr.search);
            inputs.push(&fr.replace);
            inputs.push(&fr.field);
        } else if let Some(rp) = &self.reposition_modal {
            inputs.push(&rp.start);
            inputs.push(&rp.step);
        } else if self.screen == Screen::Sync {
            inputs.push(&self.sync_email);
            inputs.push(&self.sync_password);
        } else {
            inputs.extend(self.fields.iter());
            inputs.push(&self.tags);
        }
        if inputs.is_empty() {
            return false;
        }
        let current = inputs.iter().position(|f| f.read(cx).is_focused(window));
        let next = match current {
            Some(idx) if backward => (idx + inputs.len() - 1) % inputs.len(),
            Some(idx) => (idx + 1) % inputs.len(),
            None if backward => inputs.len() - 1,
            None => 0,
        };
        inputs[next].read(cx).focus(window);
        true
    }

    pub(super) fn sync_input_themes(&mut self, selection_bg: gpui::Hsla, cx: &mut App) {
        if self.last_selection_bg == Some(selection_bg) {
            return;
        }
        self.last_selection_bg = Some(selection_bg);
        let sel = Some(selection_bg);
        for input in [
            &self.sync_email,
            &self.sync_password,
            &self.tags,
            &self.query,
        ] {
            input.update(cx, |i, _| i.set_selection_color(sel));
        }
        for input in &self.fields {
            input.update(cx, |i, _| i.set_selection_color(sel));
        }
        if let Some((_, input)) = &self.deck_form {
            input.update(cx, |i, _| i.set_selection_color(sel));
        }
        if let Some((_, input)) = &self.deck_desc {
            input.update(cx, |i, _| i.set_selection_color(sel));
        }
        if let Some((_, input)) = &self.set_due_modal {
            input.update(cx, |i, _| i.set_selection_color(sel));
        }
        if let Some(opts) = &self.deck_options {
            for input in [
                &opts.new_per_day,
                &opts.reviews_per_day,
                &opts.learn_steps,
                &opts.relearn_steps,
                &opts.desired_retention,
                &opts.fsrs_params,
                &opts.preset_name,
                &opts.max_interval,
                &opts.starting_ease,
                &opts.leech_threshold,
                &opts.timer_limit,
            ] {
                input.update(cx, |i, _| i.set_selection_color(sel));
            }
        }
        if let Some(fm) = &self.filtered_modal {
            for input in [&fm.name, &fm.search, &fm.limit] {
                input.update(cx, |i, _| i.set_selection_color(sel));
            }
        }
    }

    pub(super) fn step_animations(&mut self) -> bool {
        let now = Instant::now();
        let mut active = false;
        if self.stats_pill_spring.step(now) {
            active = true;
        }
        if self.pref_theme_spring.step(now) {
            active = true;
        }
        if self.study_progress_spring.step(now) {
            active = true;
        }
        if let Some((_, started)) = &self.closing_modal {
            if started.elapsed() >= motion::MICRO {
                self.closing_modal = None;
            } else {
                active = true;
            }
        }
        active
    }

    pub(super) fn clear_fields(&self, cx: &mut App) {
        for field in &self.fields {
            field.update(cx, |field, cx| field.set_value(String::new(), cx));
        }
    }

    pub(super) fn focus_first(&self, window: &mut Window, cx: &App) {
        if let Some(field) = self.fields.first() {
            field.read(cx).focus(window);
        }
    }

    fn update_deck_rows(&mut self, view: Option<&StudyView>) {
        let Some(view) = view else { return };
        if self
            .deck_snapshot
            .as_ref()
            .is_some_and(|old| std::sync::Arc::ptr_eq(old, &view.decks))
        {
            return;
        }
        self.deck_snapshot = Some(view.decks.clone());
        self.deck_rows.clear();
        let mut hidden_depth = None;
        for (index, deck) in view.decks.iter().enumerate() {
            if hidden_depth.is_some_and(|depth| deck.depth > depth) {
                continue;
            }
            hidden_depth = self.collapsed.contains(&deck.id).then_some(deck.depth);
            self.deck_rows.push(index);
        }
    }
}

impl Tempo {
    pub(super) fn go(&mut self, screen: Screen, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.view.is_none() {
            return;
        }
        if screen != self.desktop.screen {
            self.desktop.prev_screen = self.desktop.screen;
            crate::macos_bridge::haptic_alignment();
        }
        if screen != Screen::Review {
            self.desktop.stop_audio();
            self.desktop.review_edit = false;
            self.desktop.flag_menu = false;
            self.desktop.review_more_open = false;
        }
        self.desktop.screen = screen;
        self.error = None;
        self.answer = false;
        self.comparison = None;
        self.shown = Instant::now();
        self.update_surface(window, cx);
        self.focus.focus(window);
        match screen {
            Screen::Decks => self.load_today(window, cx),
            Screen::Review => self.autoplay_current(),
            Screen::Browse => {
                self.load_note_types(window, cx);
                self.load_all_tags(window, cx);
                self.search(window, cx);
            }
            Screen::Stats => self.load_stats(window, cx),
            Screen::Sync => self.check_sync_status(window, cx),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn autoplay_current(&mut self) {
        if self.desktop.screen == Screen::Review && self.desktop.autoplay {
            self.replay_audio();
        }
    }

    pub(super) fn replay_audio(&mut self) {
        let Some(view) = &self.view else { return };
        let Some(card) = &view.card else { return };
        if let Some(first) = card.presentation.sounds(self.answer).first() {
            self.desktop.play_sound(&view.media, first);
        }
    }

    fn current_card(&self) -> Option<&tempo_review::study::ReviewCard> {
        self.view.as_ref().and_then(|v| v.card.as_ref())
    }

    pub(super) fn bury_current_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.current_card() {
            let id = card.card_id;
            self.submit(Request::BuryCards(vec![id]), window, cx);
        }
    }

    pub(super) fn suspend_current_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.current_card() {
            let id = card.card_id;
            self.submit(Request::SuspendCards(vec![id]), window, cx);
        }
    }

    pub(super) fn suspend_current_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.current_card() {
            let id = card.note_id;
            self.submit(Request::SuspendNotes(vec![id]), window, cx);
        }
    }

    pub(super) fn toggle_mark_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.current_card() {
            let id = card.note_id;
            self.submit(Request::ToggleMark(vec![id]), window, cx);
        }
    }

    pub(super) fn flag_current_card(
        &mut self,
        flag: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = self.current_card() {
            let id = card.card_id;
            self.desktop.flag_menu = false;
            self.submit(Request::SetUserFlag(vec![id], flag), window, cx);
        }
    }

    pub(super) fn edit_current_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.current_card() else {
            return;
        };
        let note_id = card.note_id;
        self.desktop.review_edit = true;
        self.load_note_types(window, cx);
        self.select_note(note_id, window, cx);
        cx.notify();
    }

    pub(super) fn open_current_card_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.current_card() else {
            return;
        };
        let card_id = card.card_id;
        self.open_card_info(card_id, window, cx);
    }

    fn open_card_info(&self, card_id: i64, window: &Window, cx: &mut Context<Self>) {
        self.read(
            window,
            cx,
            move |study| study.card_info(card_id),
            |this, result, _, _| match result {
                Ok(info) => this.desktop.card_info = Some(info),
                Err(error) => this.error = Some(error.to_string()),
            },
        );
    }

    pub(super) fn load_note_types(&self, window: &Window, cx: &mut Context<Self>) {
        if !self.desktop.models.is_empty() {
            return;
        }
        self.read(
            window,
            cx,
            StudySession::note_types,
            |this, result, _, _| {
                if let Ok(models) = result {
                    this.desktop.models = models;
                }
            },
        );
    }

    fn check_sync_status(&self, window: &Window, cx: &mut Context<Self>) {
        self.read(
            window,
            cx,
            |study| Ok(study.is_signed_in()),
            |this, result, _, _| {
                if let Ok(signed_in) = result {
                    this.desktop.sync_signed_in = signed_in;
                }
            },
        );
    }

    fn read<T: Send + 'static>(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        read: impl FnOnce(&mut StudySession) -> Result<T> + Send + 'static,
        apply: impl FnOnce(&mut Self, Result<T>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let result = self.worker.query(read);
        cx.spawn_in(window, async move |entity, cx| {
            let result = result
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Collection worker stopped.")));
            let _ = entity.update_in(cx, |this, window, cx| {
                apply(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_today(&self, window: &Window, cx: &mut Context<Self>) {
        self.read(
            window,
            cx,
            StudySession::studied_today,
            |this, result, _, _| {
                if this.desktop.screen == Screen::Decks {
                    this.desktop.today = result.ok();
                }
            },
        );
    }

    pub(super) fn load_all_tags(&self, window: &Window, cx: &mut Context<Self>) {
        self.read(
            window,
            cx,
            StudySession::all_tags,
            |this, result, _, _| {
                if let Ok(tags) = result {
                    this.desktop.all_tags = tags;
                }
            },
        );
    }

    pub(super) fn load_stats(&self, window: &Window, cx: &mut Context<Self>) {
        let days = self.desktop.stats_days;
        let query = self.desktop.stats_query.clone();
        self.read(
            window,
            cx,
            move |study| study.stats_and_summary(&query, days),
            |this, result, _, _| match result {
                Ok((stats, summary)) => {
                    this.desktop.stats = Some(stats);
                    this.desktop.stats_summary = Some(summary);
                }
                Err(error) => this.error = Some(error.to_string()),
            },
        );
    }

    pub(super) fn search(&mut self, window: &Window, cx: &mut Context<Self>) {
        let query = self.desktop.query.read(cx).value();
        if query != self.desktop.applied_query {
            self.desktop.offset = 0;
            self.desktop.applied_query.clone_from(&query);
        }
        let offset = self.desktop.offset;
        let mode = self.desktop.mode;
        let sort = self.desktop.sort_col.to_sort_mode(self.desktop.sort_rev);
        self.desktop.query_revision = self.desktop.query_revision.wrapping_add(1);
        let revision = self.desktop.query_revision;
        self.read(
            window,
            cx,
            move |study| study.browse_sorted(&query, mode, sort, offset),
            move |this, result, _, _| {
                if this.desktop.screen != Screen::Browse || this.desktop.query_revision != revision
                {
                    return;
                }
                match result {
                    Ok(page) => {
                        this.desktop.browse_row_cache = page
                            .rows
                            .iter()
                            .map(|row| {
                                let mut prefix = String::new();
                                if row.flag > 0 {
                                    prefix.push_str(&format!("⚑{} ", row.flag));
                                }
                                if row.suspended {
                                    prefix.push_str("[Susp] ");
                                }
                                if row.buried {
                                    prefix.push_str("[Bury] ");
                                }
                                prefix.push_str(&row.title);
                                let ivl = if row.interval > 0 {
                                    format!("{}d", row.interval)
                                } else {
                                    "-".to_owned()
                                };
                                (prefix, ivl)
                            })
                            .collect();
                        this.desktop.offset = page.offset;
                        this.desktop.results = Some(page);
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error.to_string()),
                }
            },
        );
    }

    fn select_note(&mut self, id: i64, window: &Window, cx: &mut Context<Self>) {
        self.desktop.edit_revision = self.desktop.edit_revision.wrapping_add(1);
        let revision = self.desktop.edit_revision;
        self.read(
            window,
            cx,
            move |study| study.note_draft(id),
            move |this, result, _, cx| {
                if !matches!(this.desktop.screen, Screen::Browse | Screen::Review)
                    || this.desktop.edit_revision != revision
                {
                    return;
                }
                match result {
                    Ok(NoteDraft {
                        id,
                        model,
                        fields,
                        tags,
                    }) => {
                        this.desktop.note = Some(id);
                        this.set_model(model, fields, tags, cx);
                    }
                    Err(error) => this.error = Some(error.to_string()),
                }
            },
        );
    }

    fn open_deck_options(&mut self, deck_id: i64, window: &Window, cx: &mut Context<Self>) {
        self.read(
            window,
            cx,
            move |study| {
                let options = study.get_deck_config(deck_id)?;
                let presets = study.list_presets()?;
                Ok((options, presets))
            },
            move |this, result, _, cx| match result {
                Ok((options, presets)) => {
                    let learn_str = options
                        .learn_steps
                        .iter()
                        .map(|v| format!("{v}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let relearn_str = options
                        .relearn_steps
                        .iter()
                        .map(|v| format!("{v}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let params_str = options
                        .fsrs_params
                        .iter()
                        .map(|v| format!("{v:.4}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    this.desktop.deck_options = Some(DeckOptionsState {
                        deck_id,
                        tab: 0,
                        new_per_day: cx.new(|cx| {
                            TextInput::new(options.new_per_day.to_string(), "20", cx)
                        }),
                        reviews_per_day: cx.new(|cx| {
                            TextInput::new(options.reviews_per_day.to_string(), "200", cx)
                        }),
                        learn_steps: cx.new(|cx| TextInput::new(learn_str, "1 10", cx)),
                        relearn_steps: cx.new(|cx| TextInput::new(relearn_str, "10", cx)),
                        desired_retention: cx.new(|cx| {
                            TextInput::new(
                                format!("{:.2}", options.desired_retention),
                                "0.90",
                                cx,
                            )
                        }),
                        fsrs_params: cx.new(|cx| {
                            TextInput::new(params_str, "FSRS weights (comma-separated)", cx)
                        }),
                        preset_name: cx.new(|cx| {
                            TextInput::new(options.preset_name.clone(), "Preset name", cx)
                        }),
                        max_interval: cx.new(|cx| {
                            TextInput::new(options.max_interval.to_string(), "36500", cx)
                        }),
                        starting_ease: cx.new(|cx| {
                            TextInput::new(format!("{:.2}", options.starting_ease), "2.50", cx)
                        }),
                        leech_threshold: cx.new(|cx| {
                            TextInput::new(options.leech_threshold.to_string(), "8", cx)
                        }),
                        timer_limit: cx.new(|cx| {
                            TextInput::new(options.timer_limit.to_string(), "60", cx)
                        }),
                        validation_error: None,
                        options,
                        presets,
                    });
                }
                Err(error) => this.error = Some(error.to_string()),
            },
        );
    }

    fn open_custom_study_modal(&mut self, deck_id: i64, deck_name: String, window: &mut Window, cx: &mut Context<Self>) {
        let amount = cx.new(|cx| TextInput::new("20".into(), "Amount / Days", cx));
        let tags = cx.new(|cx| TextInput::new(String::new(), "Tags (space-separated)", cx));
        amount.read(cx).focus(window);
        self.desktop.custom_study_modal = Some(CustomStudyModalState {
            deck_id,
            deck_name,
            preset_idx: 0,
            amount,
            tags,
            cram_kind: CustomStudyCramKind::Due,
        });
        self.update_surface(window, cx);
        cx.notify();
    }

    fn export_selected_apkg(
        &mut self,
        card_ids: Vec<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.choosing_file || card_ids.is_empty() {
            return;
        }
        self.choosing_file = true;
        let dir = self.desktop.folder.clone();
        let save = cx.prompt_for_new_path(&dir, Some("selected.apkg"));
        cx.spawn_in(window, async move |app, cx| {
            let selection = save.await;
            let _ = app.update_in(cx, |this, window, cx| {
                this.choosing_file = false;
                if let Ok(Ok(Some(path))) = selection {
                    this.read(
                        window,
                        cx,
                        move |study| study.export_selected_apkg(&path, &card_ids, true, true, true),
                        |this, res, _, _| match res {
                            Ok(()) => this.error = None,
                            Err(e) => this.error = Some(e.to_string()),
                        },
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn submit_active_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((ids, input)) = self.desktop.set_due_modal.take() {
            let days = input.read(cx).value();
            self.update_surface(window, cx);
            self.submit(Request::SetDueDate(ids, days), window, cx);
            return true;
        }
        if let Some((deck_id, input)) = self.desktop.deck_desc.take() {
            let desc = input.read(cx).value();
            self.update_surface(window, cx);
            self.submit(Request::SetDeckDescription(deck_id, desc), window, cx);
            return true;
        }
        if self.desktop.filtered_modal.is_some() {
            self.submit_filtered_modal(window, cx);
            return true;
        }
        if self.desktop.deck_options.is_some() {
            self.submit_deck_options(window, cx);
            return true;
        }
        if self.desktop.custom_study_modal.is_some() {
            self.submit_custom_study(window, cx);
            return true;
        }
        if self.desktop.bulk_tags_modal.is_some() {
            self.submit_bulk_tags(window, cx);
            return true;
        }
        if self.desktop.reposition_modal.is_some() {
            self.submit_reposition(window, cx);
            return true;
        }
        if self.desktop.find_replace_modal.is_some() {
            self.submit_find_replace(window, cx);
            return true;
        }
        false
    }

    fn submit_filtered_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fm) = self.desktop.filtered_modal.as_mut() else {
            return;
        };
        let name = fm.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            fm.validation_error = Some("Deck name cannot be empty.".into());
            cx.notify();
            return;
        }
        let limit_raw = fm.limit.read(cx).value();
        let Ok(limit) = limit_raw.trim().parse::<u32>() else {
            fm.validation_error = Some("Limit must be a valid positive number.".into());
            cx.notify();
            return;
        };
        let cfg = FilteredDeckConfig {
            name,
            search: fm.search.read(cx).value(),
            limit,
            order: fm.order,
            reschedule: fm.reschedule,
            second_search: None,
        };
        let editing_id = fm.editing_id;
        self.desktop.filtered_modal = None;
        self.update_surface(window, cx);
        if let Some(id) = editing_id {
            self.submit(Request::UpdateFilteredDeck(id, cfg), window, cx);
        } else {
            self.submit(Request::CreateFilteredDeck(cfg), window, cx);
        }
    }

    fn submit_deck_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opts) = self.desktop.deck_options.as_mut() else {
            return;
        };
        let Ok(new_per_day) = opts.new_per_day.read(cx).value().trim().parse::<u32>() else {
            opts.validation_error = Some("New cards/day must be a valid integer.".into());
            cx.notify();
            return;
        };
        let Ok(reviews_per_day) = opts.reviews_per_day.read(cx).value().trim().parse::<u32>() else {
            opts.validation_error = Some("Reviews/day must be a valid integer.".into());
            cx.notify();
            return;
        };
        let Ok(desired_retention) = opts.desired_retention.read(cx).value().trim().parse::<f32>() else {
            opts.validation_error = Some("Desired retention must be a decimal (e.g. 0.90).".into());
            cx.notify();
            return;
        };
        if !(0.70..=0.99).contains(&desired_retention) {
            opts.validation_error = Some("Desired retention must be between 0.70 and 0.99.".into());
            cx.notify();
            return;
        }
        let Ok(max_interval) = opts.max_interval.read(cx).value().trim().parse::<u32>() else {
            opts.validation_error = Some("Max interval must be a valid integer.".into());
            cx.notify();
            return;
        };
        let Ok(starting_ease) = opts.starting_ease.read(cx).value().trim().parse::<f32>() else {
            opts.validation_error = Some("Starting ease must be a number (e.g. 2.50).".into());
            cx.notify();
            return;
        };
        let Ok(leech_threshold) = opts.leech_threshold.read(cx).value().trim().parse::<u32>() else {
            opts.validation_error = Some("Leech threshold must be a valid integer.".into());
            cx.notify();
            return;
        };
        let Ok(timer_limit) = opts.timer_limit.read(cx).value().trim().parse::<u32>() else {
            opts.validation_error = Some("Timer limit must be a valid integer (seconds).".into());
            cx.notify();
            return;
        };
        let mut updated = opts.options.clone();
        updated.new_per_day = new_per_day;
        updated.reviews_per_day = reviews_per_day;
        updated.learn_steps = opts
            .learn_steps
            .read(cx)
            .value()
            .split_whitespace()
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        updated.relearn_steps = opts
            .relearn_steps
            .read(cx)
            .value()
            .split_whitespace()
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        updated.desired_retention = desired_retention;
        updated.fsrs_params = opts
            .fsrs_params
            .read(cx)
            .value()
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok())
            .collect();
        updated.max_interval = max_interval;
        updated.starting_ease = starting_ease;
        updated.leech_threshold = leech_threshold;
        updated.timer_limit = timer_limit;
        let deck_id = opts.deck_id;
        self.desktop.deck_options = None;
        self.update_surface(window, cx);
        self.submit(Request::UpdateDeckConfig(deck_id, updated), window, cx);
    }

    fn submit_custom_study(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cs) = self.desktop.custom_study_modal.take() else {
            return;
        };
        let amt = cs.amount.read(cx).value().trim().parse::<i32>().unwrap_or(20);
        let u_amt = amt.max(1) as u32;
        let tags: Vec<String> = cs
            .tags
            .read(cx)
            .value()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let preset = match cs.preset_idx {
            0 => CustomStudyPreset::IncreaseNewLimit(amt),
            1 => CustomStudyPreset::IncreaseReviewLimit(amt),
            2 => CustomStudyPreset::ReviewForgotten { days: u_amt },
            3 => CustomStudyPreset::ReviewAhead { days: u_amt },
            4 => CustomStudyPreset::PreviewNew { days: u_amt },
            _ => CustomStudyPreset::StudyByTag {
                kind: cs.cram_kind,
                limit: u_amt,
                include_tags: tags,
                exclude_tags: vec![],
            },
        };
        self.update_surface(window, cx);
        self.submit(Request::CustomStudy(cs.deck_id, preset), window, cx);
    }

    fn submit_bulk_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bt) = self.desktop.bulk_tags_modal.take() else {
            return;
        };
        let tags = bt.tags.read(cx).value();
        self.update_surface(window, cx);
        if bt.is_remove {
            self.submit(Request::RemoveTags(bt.note_ids, tags), window, cx);
        } else {
            self.submit(Request::AddTags(bt.note_ids, tags), window, cx);
        }
    }

    fn submit_reposition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rp) = self.desktop.reposition_modal.as_mut() else {
            return;
        };
        let Ok(start) = rp.start.read(cx).value().trim().parse::<u32>() else {
            rp.validation_error = Some("Start position must be a positive integer.".into());
            cx.notify();
            return;
        };
        let Ok(step) = rp.step.read(cx).value().trim().parse::<u32>() else {
            rp.validation_error = Some("Step must be a positive integer.".into());
            cx.notify();
            return;
        };
        let rp = self.desktop.reposition_modal.take().unwrap();
        self.update_surface(window, cx);
        self.submit(
            Request::RepositionCards(rp.card_ids, start, step, rp.randomize, rp.shift),
            window,
            cx,
        );
    }

    fn submit_find_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fr) = self.desktop.find_replace_modal.take() else {
            return;
        };
        let search = fr.search.read(cx).value();
        let replace = fr.replace.read(cx).value();
        let field_raw = fr.field.read(cx).value();
        let field = (!field_raw.trim().is_empty()).then_some(field_raw);
        self.update_surface(window, cx);
        self.submit(
            Request::FindAndReplace(fr.note_ids, search, replace, field),
            window,
            cx,
        );
    }

    fn open_deck_description(&mut self, deck_id: i64, window: &Window, cx: &mut Context<Self>) {
        self.read(
            window,
            cx,
            move |study| study.get_deck_description(deck_id),
            move |this, result, _, cx| match result {
                Ok(desc) => {
                    this.desktop.deck_desc = Some((
                        deck_id,
                        cx.new(|cx| TextInput::multiline(desc, "Deck description", cx)),
                    ));
                }
                Err(error) => this.error = Some(error.to_string()),
            },
        );
    }

    fn export_package(&mut self, is_colpkg: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.choosing_file {
            return;
        }
        self.choosing_file = true;
        let dir = self.desktop.folder.clone();
        let default_name = if is_colpkg {
            "collection.colpkg"
        } else {
            "deck.apkg"
        };
        let prompt = cx.prompt_for_new_path(&dir, Some(default_name));
        cx.spawn_in(window, async move |app, cx| {
            let choice = prompt.await;
            let _ = app.update_in(cx, |this, window, cx| {
                this.choosing_file = false;
                if let Ok(Ok(Some(path))) = choice {
                    this.read(
                        window,
                        cx,
                        move |study| {
                            if is_colpkg {
                                study.export_colpkg(&path, true, false)?;
                            } else {
                                study.export_apkg(&path, "", true, true, false)?;
                            }
                            Ok(path)
                        },
                        |this, result, _, _| match result {
                            Ok(p) => {
                                if let Some(view) = this.view.as_mut() {
                                    view.message = Some(format!("Exported {}", p.display()));
                                }
                            }
                            Err(e) => this.error = Some(e.to_string()),
                        },
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn attach_media_to_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.choosing_file {
            return;
        }
        self.choosing_file = true;
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Attach image or audio file".into()),
        });
        let target_idx = self
            .desktop
            .fields
            .iter()
            .position(|f| f.read(cx).is_focused(window))
            .unwrap_or(0);
        cx.spawn_in(window, async move |app, cx| {
            let selection = selection.await;
            let _ = app.update_in(cx, |this, window, cx| {
                this.choosing_file = false;
                if let Ok(Ok(Some(paths))) = selection
                    && let Some(path) = paths.into_iter().next()
                {
                    this.read(
                        window,
                        cx,
                        move |study| study.add_media_file(&path),
                        move |this, result, _, cx| match result {
                            Ok(filename) => {
                                let ext = Path::new(&filename)
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("")
                                    .to_ascii_lowercase();
                                let tag = if matches!(
                                    ext.as_str(),
                                    "mp3" | "wav" | "ogg" | "m4a" | "aac" | "flac"
                                ) {
                                    format!("[sound:{filename}]")
                                } else {
                                    format!("<img src=\"{filename}\">")
                                };
                                if let Some(field) = this.desktop.fields.get(target_idx) {
                                    field.update(cx, |f, cx| {
                                        let mut val = f.value();
                                        if !val.is_empty() && !val.ends_with('\n') {
                                            val.push('\n');
                                        }
                                        val.push_str(&tag);
                                        f.set_value(val, cx);
                                    });
                                }
                            }
                            Err(e) => this.error = Some(e.to_string()),
                        },
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view.is_none() || self.busy {
            return;
        }
        self.go(Screen::Add, window, cx);
        self.desktop.note = None;
        self.desktop.add_deck = self.view.as_ref().map_or(1, |view| view.deck);
        self.desktop.model = None;
        self.read(
            window,
            cx,
            StudySession::note_types,
            |this, result, window, cx| {
                if this.desktop.screen != Screen::Add {
                    return;
                }
                match result {
                    Ok(models) => {
                        if let Some(model) = models.first().cloned() {
                            this.set_model(model, vec![], String::new(), cx);
                            this.desktop.focus_first(window, cx);
                        }
                        this.desktop.models = models;
                    }
                    Err(error) => this.error = Some(error.to_string()),
                }
            },
        );
    }

    fn set_model(
        &mut self,
        model: NoteTypeChoice,
        values: Vec<String>,
        tags: String,
        cx: &mut App,
    ) {
        let mut values = values.into_iter();
        self.desktop.fields = model
            .fields
            .iter()
            .map(|name| {
                let value = values.next().unwrap_or_default();
                cx.new(|cx| TextInput::multiline(value, name.clone(), cx))
            })
            .collect();
        self.desktop
            .tags
            .update(cx, |field, cx| field.set_value(tags, cx));
        self.desktop.model = Some(model);
    }

    pub(super) fn save_note(&mut self, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = &self.desktop.model else {
            return;
        };
        let fields = self
            .desktop
            .fields
            .iter()
            .map(|field| field.read(cx).value())
            .collect();
        let tags = self.desktop.tags.read(cx).value();
        let request = if editing {
            let Some(note) = self.desktop.note else {
                return;
            };
            Request::EditNote(note, model.id, fields, tags)
        } else {
            Request::AddNote(self.desktop.add_deck, model.id, fields, tags)
        };
        self.submit(request, window, cx);
    }

    pub(super) fn toolbar(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let current = self.desktop.screen;
        let view = self.view.as_ref();
        let title: SharedString = match current {
            Screen::Decks => "Decks".into(),
            Screen::Overview => view
                .map(|v| v.name.clone())
                .unwrap_or_else(|| "Deck Overview".to_owned())
                .into(),
            Screen::Review => view
                .map(|v| format!("Review · {}", v.name))
                .unwrap_or_else(|| "Review".to_owned())
                .into(),
            Screen::Add => "Add Note".into(),
            Screen::Browse => "Browse Collection".into(),
            Screen::Stats => "Statistics".into(),
            Screen::Sync => "AnkiWeb Sync".into(),
            Screen::Preferences => "Preferences".into(),
        };

        #[allow(unused_mut)]
        let mut left = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .when(current == Screen::Overview, |el| {
                el.child(
                    control("nav-back-decks", "‹ Decks", colors, false).on_click(
                        cx.listener(|this, _, window, cx| this.go(Screen::Decks, window, cx)),
                    ),
                )
            })
            .when(current == Screen::Review, |el| {
                el.child(
                    control("nav-back-overview", "‹ Overview", colors, false).on_click(
                        cx.listener(|this, _, window, cx| this.go(Screen::Overview, window, cx)),
                    ),
                )
            })
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(colors.text))
                    .child(title),
            );

        #[cfg(not(all(target_os = "macos", feature = "desktop")))]
        {
            let mut navigation = div().flex().items_center().gap(px(4.)).ml(px(12.));
            for (candidate, name) in [
                (Screen::Decks, "Decks"),
                (Screen::Add, "Add"),
                (Screen::Browse, "Browse"),
                (Screen::Stats, "Stats"),
                (Screen::Sync, "Sync"),
                (Screen::Preferences, "Preferences"),
            ] {
                let selected = candidate == current
                    || candidate == Screen::Decks
                        && matches!(current, Screen::Overview | Screen::Review);
                navigation = navigation.child(
                    control(name, name, colors, selected).on_click(cx.listener(
                        move |this, _, window, cx| {
                            if candidate == Screen::Add {
                                this.open_add(window, cx);
                            } else {
                                this.go(candidate, window, cx);
                            }
                        },
                    )),
                );
            }
            left = left.child(navigation);
        }

        let right = match current {
            Screen::Review => view.map(|v| {
                let c = v.counts;
                div()
                    .h(px(26.))
                    .px(px(10.))
                    .rounded_full()
                    .bg(colors.pill_bg())
                    .border_1()
                    .border_color(colors.hairline())
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().text_color(rgb(colors.new)).child(format!("{} New", c.new)))
                    .child(div().w(px(1.)).h(px(12.)).bg(colors.hairline()))
                    .child(
                        div()
                            .text_color(rgb(colors.learning))
                            .child(format!("{} Learn", c.learning)),
                    )
                    .child(div().w(px(1.)).h(px(12.)).bg(colors.hairline()))
                    .child(div().text_color(rgb(colors.due)).child(format!("{} Due", c.review)))
                    .into_any_element()
            }),
            Screen::Decks => self.desktop.today.as_ref().map(|today| {
                div()
                    .h(px(26.))
                    .px(px(12.))
                    .rounded_full()
                    .bg(colors.pill_bg())
                    .border_1()
                    .border_color(colors.hairline())
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .text_color(rgb(colors.subdued))
                    .child(anki_text(today))
                    .into_any_element()
            }),
            Screen::Sync => Some(
                div()
                    .h(px(26.))
                    .px(px(10.))
                    .rounded_full()
                    .bg(if self.desktop.sync_signed_in {
                        colors.accent_tint()
                    } else {
                        colors.pill_bg()
                    })
                    .border_1()
                    .border_color(colors.hairline())
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if self.desktop.sync_signed_in {
                        rgb(colors.accent)
                    } else {
                        rgb(colors.subdued)
                    })
                    .child(if self.desktop.sync_signed_in {
                        "AnkiWeb Connected"
                    } else {
                        "Not Signed In"
                    })
                    .into_any_element(),
            ),
            _ => None,
        };

        let mut root = div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col();

        #[cfg(all(target_os = "macos", feature = "desktop"))]
        {
            root = root.pt(px(52.));
            let show_strip = matches!(
                current,
                Screen::Overview | Screen::Review | Screen::Decks | Screen::Sync
            );
            if show_strip {
                root = root.child(
                    div()
                        .w_full()
                        .h(px(36.))
                        .px(px(20.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .bg(colors.window_glass())
                        .border_b_1()
                        .border_color(colors.hairline())
                        .child(left)
                        .children(right),
                );
            }
        }

        #[cfg(not(all(target_os = "macos", feature = "desktop")))]
        {
            root = root
                .bg(colors.window_glass())
                .child(div().w_full().h(px(48.)).flex_none())
                .child(
                    div()
                        .w_full()
                        .h(px(38.))
                        .px(px(20.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(colors.hairline())
                        .child(left)
                        .children(right),
                );
        }

        root
    }

    pub(super) fn screen(&mut self, colors: Palette, cx: &mut Context<Self>) -> AnyElement {
        let is_web_review = self.desktop.screen == Screen::Review
            && self
                .current_card()
                .is_some_and(|c| matches!(c.presentation, Presentation::Web(_)));
        let nav_dir: f32 = match (self.desktop.prev_screen, self.desktop.screen) {
            (Screen::Decks, Screen::Overview)
            | (Screen::Overview, Screen::Review)
            | (Screen::Decks, Screen::Review) => 1.0,
            (Screen::Review, Screen::Overview)
            | (Screen::Overview, Screen::Decks)
            | (Screen::Review, Screen::Decks) => -1.0,
            _ => 0.0,
        };
        let base = match self.desktop.screen {
            Screen::Decks => self.decks(colors, cx).into_any_element(),
            Screen::Overview => self.overview(colors, cx).into_any_element(),
            Screen::Review => self.review(colors, cx).into_any_element(),
            Screen::Add => self.add(colors, cx).into_any_element(),
            Screen::Browse => self.browser(colors, cx).into_any_element(),
            Screen::Stats => self.statistics(colors, cx).into_any_element(),
            Screen::Preferences => self.preferences(colors, cx).into_any_element(),
            Screen::Sync => self.sync_screen(colors, cx).into_any_element(),
        };
        let animated = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(base)
            .with_animation(
                ("screen-enter", self.desktop.screen as usize),
                Animation::new(motion::NORMAL).with_easing(motion::apple_ease_out),
                move |el, delta| {
                    let el = el.opacity(delta);
                    if is_web_review {
                        el
                    } else if nav_dir != 0.0 {
                        el.ml(px(nav_dir * (1.0 - delta) * 12.0))
                    } else {
                        el.pt(px((1.0 - delta) * 6.0))
                    }
                },
            );
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(animated)
            .children(self.active_modal(colors, cx))
            .into_any_element()
    }

    fn decks(&mut self, colors: Palette, cx: &mut Context<Self>) -> Div {
        if self.view.is_none() && self.busy {
            return centered("Opening Collection", "Loading decks…", colors);
        }
        self.desktop.update_deck_rows(self.view.as_ref());
        let row_count = self.desktop.deck_rows.len();
        let expand_epoch = self.desktop.expand_epoch as usize;
        let list_height = (row_count as f32 * 38.).max(38.);
        let rows = uniform_list(
            "decks",
            row_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(view) = &this.view else {
                    return Vec::new();
                };
                range
                    .map(|i| {
                        let index = this.desktop.deck_rows[i];
                        let deck = &view.decks[index];
                        let id = deck.id;
                        let name = deck.name.clone();
                        let counts = if id == view.deck {
                            view.counts
                        } else {
                            deck.counts
                        };
                        let has_children = view
                            .decks
                            .get(index + 1)
                            .is_some_and(|next| next.depth > deck.depth);
                        let depth = deck.depth;
                        let collapsed = this.desktop.collapsed.contains(&id);
                        let background: gpui::Hsla = if i.is_multiple_of(2) {
                            gpui::transparent_black().into()
                        } else {
                            colors.pill_bg()
                        };
                        let row = div()
                            .id(("deck-row", id as usize))
                            .w_full()
                            .h(px(38.))
                            .px(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .bg(background)
                            .when(i + 1 < row_count, |el| {
                                el.border_b_1().border_color(colors.hairline())
                            })
                            .hover(|style| style.bg(colors.pill_hover()))
                            .child(div().w(px(depth.min(15) as f32 * 15.)).flex_none())
                            .child(if has_children {
                                div()
                                    .id(("collapse", id as usize))
                                    .w(px(22.))
                                    .text_center()
                                    .text_color(rgb(colors.subdued))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.desktop.collapsed.remove(&id) {
                                            this.desktop.collapsed.insert(id);
                                        } else {
                                            this.desktop.expand_epoch =
                                                this.desktop.expand_epoch.wrapping_add(1);
                                        }
                                        this.desktop.deck_snapshot = None;
                                        cx.stop_propagation();
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .child(if collapsed { "▸" } else { "▾" })
                                            .with_animation(
                                                SharedString::from(format!(
                                                    "deck-chevron-{}-{}",
                                                    id, collapsed as usize
                                                )),
                                                Animation::new(motion::MICRO)
                                                    .with_easing(motion::apple_ease_out),
                                                |el, delta| el.opacity(0.45 + 0.55 * delta),
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                div().w(px(22.)).flex_none().into_any_element()
                            })
                            .child(
                                div()
                                    .id(("select", id as usize))
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .overflow_hidden()
                                    .cursor_pointer()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.text))
                                    .hover(|style| style.text_color(rgb(colors.accent)))
                                    .child(name.clone())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.desktop.pending_deck = Some(id);
                                        this.go(Screen::Overview, window, cx);
                                        this.submit(Request::Select(id), window, cx);
                                    })),
                            )
                            .child(count_cell(counts.new, colors.new))
                            .child(count_cell(counts.learning, colors.learning))
                            .child(count_cell(counts.review, colors.due))
                            .child(
                                div()
                                    .id(("rename", id as usize))
                                    .w(px(28.))
                                    .h(px(24.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_color(rgb(colors.subdued))
                                    .hover(|style| style.bg(colors.pill_hover()))
                                    .child("⚙")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.desktop.deck_menu = Some((id, name.clone(), false));
                                        this.desktop.confirm_delete_deck = None;
                                        cx.notify();
                                    })),
                            );
                        if depth > 0 && expand_epoch > 0 {
                            row.with_animation(
                                SharedString::from(format!("deck-row-in-{id}-{expand_epoch}")),
                                Animation::new(motion::FAST)
                                    .with_easing(motion::apple_ease_out),
                                |el, delta| el.opacity(delta),
                            )
                            .into_any_element()
                        } else {
                            row.into_any_element()
                        }
                    })
                    .collect()
            }),
        )
        .w_full()
        .h(px(list_height))
        .flex_shrink()
        .min_h_0();
        let empty = self
            .view
            .as_ref()
            .is_some_and(StudyView::is_empty_collection);
        let list_body = if row_count == 0 {
            div()
                .h(px(140.))
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .child(div().font_weight(FontWeight::MEDIUM).child("No decks yet"))
                .child(label("Create a deck or import an .apkg package to get started.", colors))
                .into_any_element()
        } else {
            rows.into_any_element()
        };
        let section = glass_card(colors)
            .w_full()
            .max_w(px(860.))
            .max_h_full()
            .rounded_b(px(15.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(34.))
                    .flex_none()
                    .rounded_t(px(15.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .bg(colors.pill_bg())
                    .border_b_1()
                    .border_color(colors.hairline())
                    .text_color(rgb(colors.subdued))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().flex_1().child("DECK"))
                    .child(column("NEW"))
                    .child(column("LEARN"))
                    .child(column("DUE"))
                    .child(div().w(px(28.))),
            )
            .child(list_body);
        let mut dock = div()
            .max_w_full()
            .px(px(14.))
            .py(px(8.))
            .rounded(px(18.))
            .bg(colors.surface_glass())
            .border_1()
            .border_color(colors.hairline())
            .shadow(card_shadow(colors))
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(px(8.))
            .child(
                primary_control("create-deck", "Create Deck", colors).on_click(cx.listener(
                    |this, _, window, cx| this.deck_form(None, String::new(), window, cx),
                )),
            )
            .child(
                control("create-filtered", "Filtered Deck", colors, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        let name = cx.new(|cx| TextInput::new("Custom Study".into(), "Name", cx));
                        let search = cx.new(|cx| TextInput::new("is:due".into(), "Search query", cx));
                        let limit = cx.new(|cx| TextInput::new("100".into(), "100", cx));
                        name.read(cx).focus(window);
                        this.desktop.filtered_modal = Some(FilteredModalState {
                            editing_id: None,
                            name,
                            search,
                            limit,
                            order: 0,
                            reschedule: true,
                            validation_error: None,
                        });
                        cx.notify();
                    },
                )),
            )
            .child(
                control("import", "Import File", colors, false)
                    .on_click(cx.listener(|this, _, window, cx| this.choose(true, window, cx))),
            )
            .child(
                compact_control("export-apkg", "Export .apkg", colors).on_click(
                    cx.listener(|this, _, window, cx| this.export_package(false, window, cx)),
                ),
            )
            .child(
                compact_control("export-colpkg", "Export .colpkg", colors).on_click(
                    cx.listener(|this, _, window, cx| this.export_package(true, window, cx)),
                ),
            )
            .child(
                compact_control("open", "Open Collection", colors)
                    .on_click(cx.listener(|this, _, window, cx| this.choose(false, window, cx))),
            );
        if empty {
            dock = dock.child(compact_control("demo", "Try Sample Decks", colors).on_click(
                cx.listener(|this, _, window, cx| {
                    this.submit(
                        Request::Open(this.desktop.folder.join("demo.anki2"), true, true),
                        window,
                        cx,
                    );
                }),
            ));
        }
        let footer = div()
            .w_full()
            .flex_none()
            .px(px(20.))
            .pb(px(16.))
            .pt(px(4.))
            .flex()
            .justify_center()
            .child(dock);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w_full()
                    .px(px(28.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .children(self.desktop.deck_form.as_ref().map(|(id, input)| {
                        let id = *id;
                        glass_card(colors)
                            .w_full()
                            .max_w(px(860.))
                            .rounded(px(12.))
                            .p(px(12.))
                            .mb(px(12.))
                            .flex()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(if id.is_some() {
                                        "Rename deck"
                                    } else {
                                        "New deck"
                                    }),
                            )
                            .child(div().flex_1().min_w_0().child(input.clone()))
                            .child(primary_control("save-deck", "Save", colors).on_click(
                                cx.listener(|this, _, window, cx| this.save_deck_form(window, cx)),
                            ))
                            .child(control("cancel-deck", "Cancel", colors, false).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.cancel_deck_form(window, cx)
                                }),
                            ))
                    }))
                    .child(div().w_full().flex_1().min_h_0().flex().justify_center().items_start().child(section)),
            )
            .child(footer)
    }

    fn deck_form(
        &mut self,
        id: Option<i64>,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.view.is_none() {
            return;
        }
        let input = cx.new(|cx| TextInput::new(value, "Deck name", cx));
        input.read(cx).focus(window);
        self.desktop.deck_form = Some((id, input));
        cx.notify();
    }

    pub(super) fn save_deck_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, input)) = self.desktop.deck_form.take() else {
            return;
        };
        let name = input.read(cx).value();
        self.submit(
            if let Some(id) = id {
                Request::RenameDeck(id, name)
            } else {
                Request::CreateDeck(name)
            },
            window,
            cx,
        );
    }

    pub(super) fn cancel_deck_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.desktop.deck_form.take().is_some() {
            self.focus.focus(window);
            cx.notify();
        }
    }

    fn overview(&self, colors: Palette, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let Some(view) = &self.view else {
            return centered("Opening collection", "Please wait", colors).id("overview-empty");
        };
        let pending = self
            .desktop
            .pending_deck
            .filter(|&id| id != view.deck)
            .and_then(|id| view.decks.iter().find(|d| d.id == id));
        let (deck_id, name, counts) = if let Some(deck) = pending {
            (deck.id, deck.name.clone(), deck.counts)
        } else {
            (view.deck, view.name.clone(), view.counts)
        };
        let cs_name = name.clone();
        let available = counts.total() > 0 && !self.busy && pending.is_none();
        let counts = [
            ("New", counts.new, colors.new),
            ("Learning", counts.learning, colors.learning),
            ("To Review", counts.review, colors.due),
        ];
        div()
            .id("overview-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .child(
                glass_card(colors)
                    .w(px(420.))
                    .p(px(28.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(20.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center()
                            .child(name),
                    )
                    .child(
                        div()
                            .w_full()
                            .rounded(px(12.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .px(px(16.))
                            .py(px(10.))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .children(counts.map(|(name, count, color)| {
                                div()
                                    .h(px(30.))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                div()
                                                    .w(px(8.))
                                                    .h(px(8.))
                                                    .rounded_full()
                                                    .bg(rgb(color)),
                                            )
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(name),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(color))
                                            .child(count.to_string()),
                                    )
                            })),
                    )
                    .child(if available {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                primary_control("study-now", "Study Now", colors)
                                    .h(px(36.))
                                    .px(px(28.))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.go(Screen::Review, window, cx)
                                    })),
                            )
                            .child(
                                control("overview-custom-study", "Custom Study", colors, false)
                                    .h(px(36.))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_custom_study_modal(
                                            deck_id,
                                            cs_name.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(12.))
                            .child(div().text_color(rgb(colors.subdued)).child(if self.busy {
                                "Loading…"
                            } else {
                                "No cards are due in this deck."
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        control("check-due", "Check for Due Cards", colors, false)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.submit(Request::Refresh, window, cx)
                                            })),
                                    )
                                    .child(
                                        control("overview-custom-study", "Custom Study", colors, false)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.open_custom_study_modal(
                                                    deck_id,
                                                    cs_name.clone(),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    ),
                            )
                            .into_any_element()
                    }),
            )
    }

    fn ensure_cached_native_card(
        desktop: &mut Desktop,
        ticket: u64,
        native: &NativeCard,
        media: &Path,
        colors: Palette,
    ) {
        let valid = desktop
            .cached_native_card
            .as_ref()
            .is_some_and(|c| c.ticket == ticket && c.dark == colors.dark);
        if valid {
            return;
        }
        let build_face = |face: &NativeFace| -> CachedNativeFace {
            let cloze_color = if colors.dark {
                native.style.night_cloze_color.unwrap_or(colors.accent)
            } else {
                native.style.cloze_color.unwrap_or(colors.accent)
            };
            let highlights = face
                .spans
                .iter()
                .map(|span| {
                    let h = HighlightStyle {
                        font_weight: (span.attrs.bold() || span.attrs.heading())
                            .then_some(FontWeight::BOLD),
                        font_style: (span.attrs.italic() || span.attrs.quote())
                            .then_some(FontStyle::Italic),
                        color: span.attrs.cloze().then_some(rgb(cloze_color).into()),
                        background_color: span
                            .attrs
                            .code()
                            .then_some(rgb(colors.alternate).into()),
                        underline: span.attrs.underline().then_some(UnderlineStyle {
                            thickness: px(1.),
                            color: None,
                            wavy: false,
                        }),
                        strikethrough: span.attrs.strike().then_some(StrikethroughStyle {
                            thickness: px(1.),
                            color: None,
                        }),
                        ..Default::default()
                    };
                    (span.range.clone(), h)
                })
                .collect();
            CachedNativeFace {
                text: SharedString::from(face.text.clone()),
                highlights,
                image: face.image.as_ref().map(|name| media.join(name)),
            }
        };
        desktop.cached_native_card = Some(CachedNativeCard {
            ticket,
            dark: colors.dark,
            front: build_face(&native.front),
            back: build_face(&native.back),
        });
    }

    fn review(&mut self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let card_ticket = self.view.as_ref().and_then(|v| v.card.as_ref()).map(|c| c.ticket);
        if let Some(view) = &self.view
            && let Some(card) = &view.card
            && let Presentation::Native(native) = &card.presentation
        {
            Self::ensure_cached_native_card(
                &mut self.desktop,
                card.ticket,
                native,
                view.media.as_ref(),
                colors,
            );
        }
        let view = self.view.as_ref();
        let card = view.and_then(|v| v.card.as_ref());

        // Update study progress spring
        if let Some(v) = view {
            let remaining = v.counts.total() as f32;
            let progress = if remaining == 0.0 {
                1.0
            } else {
                (1.0 / (1.0 + remaining * 0.1)).clamp(0.08, 0.96)
            };
            self.desktop.study_progress_spring.set_target(progress);
        }
        let progress_ratio = self.desktop.study_progress_spring.value.clamp(0.0, 1.0);
        let elapsed_secs = self.shown.elapsed().as_secs();

        let body = if let Some(card) = card {
            match &card.presentation {
                Presentation::Native(native) => {
                    let cached = self.desktop.cached_native_card.as_ref().expect("cached native");
                    let main_face = if self.answer {
                        &cached.back
                    } else {
                        &cached.front
                    };
                    let style = native.style;
                    let pad = style.padding.unwrap_or(25.);
                    let marg = style.margin.unwrap_or(0.);
                    let sounds = card.presentation.sounds(self.answer);
                    let ticket = card.ticket;
                    let repeats_front = self.answer && native.repeats_front;
                    let front_el = repeats_front.then(|| render_cached_face(&cached.front, colors));
                    let main_el = render_cached_face(main_face, colors);
                    let back_block = if self.answer {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(13.))
                            .when(repeats_front, |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .max_w(px(680.))
                                        .h(px(1.))
                                        .bg(rgb(colors.border)),
                                )
                            })
                            .child(main_el)
                            .with_animation(
                                ("answer-reveal", ticket),
                                Animation::new(motion::FAST)
                                    .with_easing(motion::apple_ease_out),
                                |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 8.0)),
                            )
                            .into_any_element()
                    } else {
                        main_el
                    };
                    div()
                        .id("native-card")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .bg(rgb(style.background.unwrap_or(colors.surface)))
                        .text_color(rgb(style.text_color.unwrap_or(colors.text)))
                        .child(
                            div()
                                .my_auto()
                                .flex_none()
                                .flex()
                                .flex_col()
                                .items_center()
                                .font(font(style.font))
                                .map(|el| match style.align {
                                    Align::Left => el.items_start().text_left(),
                                    Align::Center => el.text_center(),
                                    Align::Right => el.items_end().text_right(),
                                })
                                .gap(px(13.))
                                .m(px(marg))
                                .py(px(pad))
                                .px(px(pad.max(30.)))
                                .text_size(px(style.size))
                                .line_height(px(style.line_height))
                                .children(front_el)
                                .child(back_block)
                                .when(!sounds.is_empty(), |el| {
                                    el.child(
                                        div().flex().flex_wrap().gap(px(6.)).children(
                                            sounds.iter().enumerate().map(|(i, s)| {
                                                let file = s.clone();
                                                control(("play-sound", i), format!("▶ {s}"), colors, false)
                                                    .on_click(cx.listener(move |this, _, _, _| {
                                                        if let Some(view) = &this.view {
                                                            this.desktop.play_sound(&view.media, &file);
                                                        }
                                                    }))
                                            }),
                                        ),
                                    )
                                })
                                .with_animation(
                                    ("card-enter", ticket),
                                    Animation::new(motion::NORMAL)
                                        .with_easing(motion::apple_ease_out),
                                    |el, delta| el.opacity(delta).pt(px((1.0 - delta) * 10.0)),
                                ),
                        )
                        .into_any_element()
                }
                Presentation::Web(_) => {
                    let web = self.web.clone();
                    let weak = cx.weak_entity();
                    if let Some(error) = web.borrow().error.clone() {
                        centered("Card unavailable", error, colors).into_any_element()
                    } else {
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                web.borrow_mut().place(bounds, window, cx);
                                if web.borrow().error.is_some() {
                                    window.defer(cx, move |_, cx| {
                                        let _ = weak.update(cx, |_, cx| cx.notify());
                                    });
                                }
                            },
                        )
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .into_any_element()
                    }
                }
            }
        } else if let Some(error) = view.and_then(|v| v.card_error.as_ref()) {
            centered("Unable to render this card", error.clone(), colors).into_any_element()
        } else {
            let deck_id = view.map_or(1, |v| v.deck);
            let deck_name = view.map_or_else(|| "Deck".to_owned(), |v| v.name.clone());
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .child(heading("Congratulations!"))
                .child(label("You have finished this deck for now.", colors))
                .child(
                    control("congrats-custom-study", "Custom Study", colors, false).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.open_custom_study_modal(deck_id, deck_name.clone(), window, cx);
                        }),
                    ),
                )
                .into_any_element()
        };
        let have_error = self.web.borrow().error.is_some();
        let mut footer = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center();
        if let Some(card) = card
            && !have_error
            && self.answer
        {
            let intervals = &card.intervals;
            let ratings = [
                ("Again", Rating::Again, "1", colors.red()),
                ("Hard", Rating::Hard, "2", colors.orange()),
                ("Good", Rating::Good, "3", rgb(colors.accent).into()),
                ("Easy", Rating::Easy, "4", colors.green()),
            ];
            let ticket = card_ticket.unwrap_or(0);
            footer = footer.child(
                div()
                    .relative()
                    .overflow_hidden()
                    .rounded(px(16.))
                    .bg(colors.elevated_bg())
                    .border_1()
                    .border_color(colors.hairline())
                    .px(px(8.))
                    .py(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(inner_highlight_strip(colors))
                    .children(ratings.into_iter().enumerate().map(
                        |(index, (name, rating, key, tint))| {
                            let is_good = index == 2;
                            let btn = if is_good {
                                primary_control(("rating", index), name, colors)
                                    .min_w(px(74.))
                                    .px(px(10.))
                                    .child(shortcut_badge(key, colors, true))
                            } else {
                                control(("rating", index), name, colors, false)
                                    .min_w(px(70.))
                                    .px(px(9.))
                                    .text_color(tint)
                                    .child(shortcut_badge(key, colors, false))
                            };
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(colors.subdued))
                                        .child(intervals[index].clone()),
                                )
                                .child(btn.on_click(cx.listener(move |this, _, window, cx| {
                                    this.grade(rating, window, cx)
                                })))
                        },
                    ))
                    .with_animation(
                        ("rating-footer", ticket),
                        Animation::new(motion::NORMAL).with_easing(motion::apple_ease_out),
                        |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 10.0)),
                    ),
            );
        } else if card.is_some() && !have_error {
            footer = footer.child(
                div()
                    .relative()
                    .overflow_hidden()
                    .rounded_full()
                    .bg(colors.elevated_bg())
                    .border_1()
                    .border_color(colors.hairline())
                    .p(px(5.))
                    .flex()
                    .items_center()
                    .child(inner_highlight_strip(colors))
                    .child(
                        primary_control("show-answer", "Show Answer", colors)
                            .h(px(34.))
                            .px(px(20.))
                            .child(shortcut_badge("Space", colors, true))
                            .on_click(cx.listener(|this, _, window, cx| this.reveal(window, cx))),
                    ),
            );
        } else {
            footer = footer.child(
                primary_control("review-overview", "Deck Overview", colors).on_click(
                    cx.listener(|this, _, window, cx| this.go(Screen::Overview, window, cx)),
                ),
            );
        }
        let can_undo = view.is_some_and(|v| v.can_undo);
        let can_redo = view.is_some_and(|v| v.can_redo);
        let undo_text = view
            .and_then(|v| v.undo_label.as_deref())
            .map(|l| format!("Undo {l}"))
            .unwrap_or_else(|| "Undo".into());
        let redo_text = view
            .and_then(|v| v.redo_label.as_deref())
            .map(|l| format!("Redo {l}"))
            .unwrap_or_else(|| "Redo".into());
        let left_bar = card.map(|card| {
            let card_id = card.card_id;
            let flag = card.flag;
            let marked = card.marked;
            let has_sounds = !card.presentation.sounds(self.answer).is_empty();
            div()
                .relative()
                .rounded_full()
                .bg(colors.card_bg())
                .border_1()
                .border_color(colors.hairline())
                .px(px(5.))
                .py(px(4.))
                .flex()
                .gap(px(3.))
                .items_center()
                .child(
                    control("rev-edit", "Edit", colors, false)
                        .h(px(25.))
                        .px(px(7.))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.edit_current_note(window, cx)),
                        ),
                )
                .child(
                    control(
                        "rev-flag",
                        if flag > 0 {
                            format!("⚑{flag}")
                        } else {
                            "⚑".into()
                        },
                        colors,
                        flag > 0,
                    )
                    .h(px(25.))
                    .px(px(7.))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.desktop.flag_menu = !this.desktop.flag_menu;
                        this.desktop.review_more_open = false;
                        this.update_surface(window, cx);
                        cx.notify();
                    })),
                )
                .child(
                    control("rev-mark", if marked { "★" } else { "☆" }, colors, marked)
                        .h(px(25.))
                        .px(px(7.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_mark_current(window, cx)
                        })),
                )
                .when(has_sounds, |el| {
                    el.child(
                        control("rev-audio", "▶", colors, false)
                            .h(px(25.))
                            .px(px(7.))
                            .on_click(cx.listener(|this, _, _, _| this.replay_audio())),
                    )
                })
                .child(
                    control("rev-more", "More ▾", colors, self.desktop.review_more_open)
                        .h(px(25.))
                        .px(px(7.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.desktop.review_more_open = !this.desktop.review_more_open;
                            this.update_surface(window, cx);
                            cx.notify();
                        })),
                )
                .when(self.desktop.review_more_open, |el| {
                    el.child(
                        div()
                            .id("rev-more-popover")
                            .absolute()
                            .bottom(px(36.))
                            .left_0()
                            .w(px(164.))
                            .rounded(px(12.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .shadow(card_shadow(colors))
                            .p(px(5.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(grouped_control("rev-info", "Card Info (I)", colors, false).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.desktop.review_more_open = false;
                                    this.update_surface(window, cx);
                                    this.open_current_card_info(window, cx);
                                }),
                            ))
                            .child(grouped_control("rev-bury", "Bury (-)", colors, false).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.desktop.review_more_open = false;
                                    this.update_surface(window, cx);
                                    this.bury_current_card(window, cx);
                                }),
                            ))
                            .child(grouped_control("rev-suspend", "Suspend (@)", colors, false).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.desktop.review_more_open = false;
                                    this.update_surface(window, cx);
                                    this.suspend_current_card(window, cx);
                                }),
                            ))
                            .child(grouped_control("rev-due", "Set Due Date…", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.desktop.review_more_open = false;
                                    let input = cx.new(|cx| {
                                        TextInput::new("0".into(), "Days (e.g. 0, 1-7)", cx)
                                    });
                                    input.read(cx).focus(window);
                                    this.desktop.set_due_modal = Some((vec![card_id], input));
                                    this.update_surface(window, cx);
                                    cx.notify();
                                }),
                            ))
                            .child(grouped_control("rev-forget", "Forget Card", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.desktop.review_more_open = false;
                                    this.update_surface(window, cx);
                                    this.submit(Request::ForgetCards(vec![card_id], false), window, cx);
                                }),
                            ))
                            .with_animation(
                                "rev-more-enter",
                                Animation::new(motion::FAST)
                                    .with_easing(motion::apple_ease_out),
                                |el, delta| el.opacity(delta).mb(px((1.0 - delta) * -6.0)),
                            ),
                    )
                })
        });
        let right_bar = div()
            .rounded_full()
            .bg(colors.card_bg())
            .border_1()
            .border_color(colors.hairline())
            .px(px(5.))
            .py(px(4.))
            .flex()
            .gap(px(3.))
            .items_center()
            .child(
                div()
                    .px(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(colors.subdued))
                    .child(format!("{:02}:{:02}", elapsed_secs / 60, elapsed_secs % 60)),
            )
            .child(
                control("undo", undo_text, colors, false)
                    .h(px(25.))
                    .px(px(8.))
                    .when(can_undo, |el| {
                        el.on_click(cx.listener(|this, _, window, cx| {
                            this.submit(Request::Undo, window, cx)
                        }))
                    })
                    .when(!can_undo, |el| {
                        el.text_color(rgb(colors.subdued))
                            .opacity(0.45)
                            .cursor_default()
                            .hover(|s| s)
                    }),
            )
            .child(
                control("redo", redo_text, colors, false)
                    .h(px(25.))
                    .px(px(8.))
                    .when(can_redo, |el| {
                        el.on_click(cx.listener(|this, _, window, cx| {
                            this.submit(Request::Redo, window, cx)
                        }))
                    })
                    .when(!can_redo, |el| {
                        el.text_color(rgb(colors.subdued))
                            .opacity(0.45)
                            .cursor_default()
                            .hover(|s| s)
                    }),
            );
        let footer_row = div()
            .flex_none()
            .h(px(74.))
            .px(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .border_t_1()
            .border_color(colors.hairline())
            .bg(colors.window_glass())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_start()
                    .children(left_bar),
            )
            .child(footer)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(right_bar),
            );
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(colors.surface_glass())
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .flex_none()
                    .bg(colors.hairline())
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(progress_ratio))
                            .bg(rgb(colors.accent)),
                    ),
            )
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .child(footer_row)
    }

    fn add(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let model_id = self.desktop.model.as_ref().map(|m| m.id);
        let model_name = self
            .desktop
            .model
            .as_ref()
            .map_or("Select Note Type", |m| m.name.as_str())
            .to_owned();
        let selected_deck = self.desktop.add_deck;
        let deck_name = self
            .view
            .as_ref()
            .and_then(|v| v.decks.iter().find(|d| d.id == selected_deck))
            .map_or("Default", |d| d.name.as_str())
            .to_owned();
        let deck_options = self
            .view
            .as_ref()
            .into_iter()
            .flat_map(|v| v.decks.iter())
            .map(|deck| {
                let id = deck.id;
                grouped_control(
                    ("add-deck", id as usize),
                    deck.name.clone(),
                    colors,
                    selected_deck == id,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.desktop.add_deck = id;
                    this.desktop.add_deck_open = false;
                    cx.notify();
                }))
            });
        let model_options = self.desktop.models.iter().cloned().map(|model| {
            let active = model_id == Some(model.id);
            grouped_control(
                ("note-type", model.id as usize),
                model.name.clone(),
                colors,
                active,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                let fields = this
                    .desktop
                    .fields
                    .iter()
                    .map(|field| field.read(cx).value())
                    .collect();
                let tags = this.desktop.tags.read(cx).value();
                this.set_model(model.clone(), fields, tags, cx);
                this.desktop.add_model_open = false;
                if let Some(field) = this.desktop.fields.first() {
                    field.read(cx).focus(window);
                }
                cx.notify();
            }))
        });
        div().flex_1().min_h_0().flex().flex_col().child(
            div()
                .id("add-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .justify_center()
                .p(px(24.))
                .child(
                    glass_card(colors)
                        .w_full()
                        .max_w(px(820.))
                        .p(px(24.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(heading("Add Note"))
                        .child(
                            div()
                                .flex()
                                .gap(px(16.))
                                .items_start()
                                .child(
                                    div()
                                        .relative()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.))
                                        .child(label("Note Type", colors))
                                        .child(
                                            control(
                                                "toggle-model-picker",
                                                format!("{model_name} ▾"),
                                                colors,
                                                self.desktop.add_model_open,
                                            )
                                            .rounded(px(8.))
                                            .justify_between()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.desktop.add_model_open =
                                                    !this.desktop.add_model_open;
                                                this.desktop.add_deck_open = false;
                                                cx.notify();
                                            })),
                                        )
                                        .when(self.desktop.add_model_open, |el| {
                                            el.child(
                                                div()
                                                    .id("model-picker-list")
                                                    .absolute()
                                                    .top(px(52.))
                                                    .left_0()
                                                    .right_0()
                                                    .max_h(px(180.))
                                                    .overflow_y_scroll()
                                                    .bg(colors.elevated_bg())
                                                    .border_1()
                                                    .border_color(colors.hairline())
                                                    .shadow(card_shadow(colors))
                                                    .rounded(px(10.))
                                                    .p(px(4.))
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.))
                                                    .children(model_options)
                                                    .with_animation(
                                                        "model-popover-enter",
                                                        Animation::new(motion::FAST)
                                                            .with_easing(motion::apple_ease_out),
                                                        |el, delta| {
                                                            el.opacity(delta)
                                                                .mt(px((1.0 - delta) * 6.0))
                                                        },
                                                    ),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .relative()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.))
                                        .child(label("Deck", colors))
                                        .child(
                                            control(
                                                "toggle-deck-picker",
                                                format!("{deck_name} ▾"),
                                                colors,
                                                self.desktop.add_deck_open,
                                            )
                                            .rounded(px(8.))
                                            .justify_between()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.desktop.add_deck_open =
                                                    !this.desktop.add_deck_open;
                                                this.desktop.add_model_open = false;
                                                cx.notify();
                                            })),
                                        )
                                        .when(self.desktop.add_deck_open, |el| {
                                            el.child(
                                                div()
                                                    .id("deck-picker-list")
                                                    .absolute()
                                                    .top(px(52.))
                                                    .left_0()
                                                    .right_0()
                                                    .max_h(px(180.))
                                                    .overflow_y_scroll()
                                                    .bg(colors.elevated_bg())
                                                    .border_1()
                                                    .border_color(colors.hairline())
                                                    .shadow(card_shadow(colors))
                                                    .rounded(px(10.))
                                                    .p(px(4.))
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.))
                                                    .children(deck_options)
                                                    .with_animation(
                                                        "deck-popover-enter",
                                                        Animation::new(motion::FAST)
                                                            .with_easing(motion::apple_ease_out),
                                                        |el, delta| {
                                                            el.opacity(delta)
                                                                .mt(px((1.0 - delta) * 6.0))
                                                        },
                                                    ),
                                            )
                                        }),
                                ),
                        )
                        .child(self.note_fields(colors))
                        .child(
                            div()
                                .pt(px(6.))
                                .flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    control("attach-media-add", "Attach Media…", colors, false)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.attach_media_to_field(window, cx)
                                        })),
                                )
                                .child(
                                    primary_control("add-note", "Add", colors).on_click(
                                        cx.listener(|this, _, window, cx| {
                                            this.save_note(false, window, cx)
                                        }),
                                    ),
                                ),
                        ),
                ),
        )
    }

    fn note_fields(&self, colors: Palette) -> Div {
        let Some(model) = &self.desktop.model else {
            return div();
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(
                model
                    .fields
                    .iter()
                    .zip(&self.desktop.fields)
                    .map(|(name, field)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(label(name.clone(), colors))
                            .child(field.clone())
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(label("Tags", colors))
                    .child(self.desktop.tags.clone()),
            )
    }

    fn browser(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mode = self.desktop.mode;
        let results = self.desktop.results.as_ref();
        let count = results.map_or(0, |page| page.rows.len());
        let total = results.map_or(0, |page| page.total);
        let offset = self.desktop.offset;
        let sort_col = self.desktop.sort_col;
        let sort_rev = self.desktop.sort_rev;
        let selected_count = if mode == BrowseMode::Cards {
            self.desktop.selected_cards.len()
        } else {
            self.desktop.selected_notes.len()
        };
        let rows = uniform_list(
            "browse-results",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(page) = &this.desktop.results else {
                    return Vec::new();
                };
                range
                    .map(|i| {
                        let row = &page.rows[i];
                        let key = row.key;
                        let note = row.note_id;
                        let checked = if mode == BrowseMode::Cards {
                            this.desktop.selected_cards.contains(&key)
                        } else {
                            this.desktop.selected_notes.contains(&note)
                        };
                        let state_label = match row.state {
                            BrowseCardState::New => "New",
                            BrowseCardState::Learning => "Learn",
                            BrowseCardState::Review => "Review",
                            BrowseCardState::Relearning => "Relearn",
                        };
                        let (title_text, ivl_text) = this
                            .desktop
                            .browse_row_cache
                            .get(i)
                            .map(|(t, ivl)| (t.clone(), ivl.clone()))
                            .unwrap_or_else(|| (row.title.clone(), "-".to_owned()));
                        div()
                            .id(("browse-row", key as usize))
                            .w_full()
                            .h(px(30.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .border_b_1()
                            .border_color(colors.hairline())
                            .bg(if this.desktop.note == Some(note) {
                                colors.accent_tint()
                            } else if i.is_multiple_of(2) {
                                colors.card_bg()
                            } else {
                                colors.elevated_bg()
                            })
                            .hover(|style| style.bg(colors.pill_hover()))
                            .child(
                                div()
                                    .id(("browse-chk", key as usize))
                                    .w(px(20.))
                                    .text_center()
                                    .text_color(rgb(if checked {
                                        colors.accent
                                    } else {
                                        colors.subdued
                                    }))
                                    .child(if checked { "☑" } else { "☐" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if mode == BrowseMode::Cards {
                                            if !this.desktop.selected_cards.remove(&key) {
                                                this.desktop.selected_cards.insert(key);
                                            }
                                            if !this.desktop.selected_notes.contains(&note) {
                                                this.desktop.selected_notes.insert(note);
                                            }
                                        } else if !this.desktop.selected_notes.remove(&note) {
                                            this.desktop.selected_notes.insert(note);
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(title_text),
                            )
                            .child(
                                div()
                                    .w(px(58.))
                                    .text_size(px(11.))
                                    .text_color(rgb(colors.subdued))
                                    .child(state_label),
                            )
                            .child(
                                div()
                                    .w(px(46.))
                                    .text_size(px(11.))
                                    .text_color(rgb(colors.subdued))
                                    .child(ivl_text),
                            )
                            .child(
                                div()
                                    .w(px(150.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_color(rgb(colors.subdued))
                                    .child(row.detail.clone()),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_note(note, window, cx)
                            }))
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0();

        let mut filter = div()
            .id("browse-sidebar")
            .w(px(190.))
            .flex_none()
            .overflow_y_scroll()
            .p(px(12.))
            .gap(px(3.))
            .flex()
            .flex_col()
            .bg(colors.window_glass())
            .border_r_1()
            .border_color(colors.hairline())
            .child(div().px(px(6.)).pb(px(4.)).child(label("Collection", colors)));
        for (text, query) in [
            ("All", ""),
            ("New", "is:new"),
            ("Learning", "is:learn"),
            ("Due", "is:due"),
            ("Suspended", "is:suspended"),
            ("Buried", "is:buried"),
            ("Marked", "tag:marked"),
        ] {
            filter = filter.child(grouped_control(text, text, colors, false).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.desktop
                        .query
                        .update(cx, |field, cx| field.set_value(query.to_owned(), cx));
                    this.desktop.offset = 0;
                    this.search(window, cx);
                }),
            ));
        }
        filter = filter.child(
            grouped_control(
                "sb-flags",
                if self.desktop.browse_sidebar_flags {
                    "▾ Flags"
                } else {
                    "▸ Flags"
                },
                colors,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.desktop.browse_sidebar_flags = !this.desktop.browse_sidebar_flags;
                cx.notify();
            })),
        );
        if self.desktop.browse_sidebar_flags {
            for (flag, name) in [
                (1usize, "Red"),
                (2, "Orange"),
                (3, "Green"),
                (4, "Blue"),
                (5, "Pink"),
                (6, "Turquoise"),
                (7, "Purple"),
            ] {
                let q = format!("flag:{flag}");
                filter = filter.child(
                    grouped_control(("sb-flag", flag), format!("  ⚑ {name}"), colors, false)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.desktop
                                .query
                                .update(cx, |field, cx| field.set_value(q.clone(), cx));
                            this.desktop.offset = 0;
                            this.search(window, cx);
                        })),
                );
            }
        }
        filter = filter.child(
            grouped_control(
                "sb-decks",
                if self.desktop.browse_sidebar_decks {
                    "▾ Decks"
                } else {
                    "▸ Decks"
                },
                colors,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.desktop.browse_sidebar_decks = !this.desktop.browse_sidebar_decks;
                cx.notify();
            })),
        );
        if self.desktop.browse_sidebar_decks
            && let Some(view) = &self.view
        {
            for deck in view.decks.iter() {
                let q = format!("deck:\"{}\"", deck.name.replace('"', "\\\""));
                filter = filter.child(
                    grouped_control(
                        ("sb-deck", deck.id as usize),
                        format!("  {}", deck.name),
                        colors,
                        false,
                    )
                    .overflow_hidden()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.desktop
                            .query
                            .update(cx, |field, cx| field.set_value(q.clone(), cx));
                        this.desktop.offset = 0;
                        this.search(window, cx);
                    })),
                );
            }
        }
        filter = filter.child(
            grouped_control(
                "sb-models",
                if self.desktop.browse_sidebar_models {
                    "▾ Note Types"
                } else {
                    "▸ Note Types"
                },
                colors,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.desktop.browse_sidebar_models = !this.desktop.browse_sidebar_models;
                cx.notify();
            })),
        );
        if self.desktop.browse_sidebar_models {
            for model in &self.desktop.models {
                let q = format!("note:\"{}\"", model.name.replace('"', "\\\""));
                filter = filter.child(
                    grouped_control(
                        ("sb-model", model.id as usize),
                        format!("  {}", model.name),
                        colors,
                        false,
                    )
                    .overflow_hidden()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.desktop
                            .query
                            .update(cx, |field, cx| field.set_value(q.clone(), cx));
                        this.desktop.offset = 0;
                        this.search(window, cx);
                    })),
                );
            }
        }
        filter = filter.child(
            grouped_control(
                "sb-tags",
                if self.desktop.browse_sidebar_tags {
                    "▾ Tags"
                } else {
                    "▸ Tags"
                },
                colors,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.desktop.browse_sidebar_tags = !this.desktop.browse_sidebar_tags;
                cx.notify();
            })),
        );
        if self.desktop.browse_sidebar_tags {
            for (idx, tag) in self.desktop.all_tags.iter().take(60).enumerate() {
                let q = format!("tag:{tag}");
                filter = filter.child(
                    grouped_control(("sb-tag", idx), format!("  #{tag}"), colors, false)
                        .overflow_hidden()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.desktop
                                .query
                                .update(cx, |field, cx| field.set_value(q.clone(), cx));
                            this.desktop.offset = 0;
                            this.search(window, cx);
                        })),
                );
            }
        }

        let sort_header = |id: &'static str, title: &'static str, col: BrowseSortColumn| {
            let active = sort_col == col;
            let arrow = if active {
                if sort_rev { " ▼" } else { " ▲" }
            } else {
                ""
            };
            div()
                .id(id)
                .cursor_pointer()
                .child(label(format!("{title}{arrow}"), colors))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.desktop.sort_col == col {
                        this.desktop.sort_rev = !this.desktop.sort_rev;
                    } else {
                        this.desktop.sort_col = col;
                        this.desktop.sort_rev = false;
                    }
                    this.desktop.offset = 0;
                    this.search(window, cx);
                }))
        };

        let selected_cards_vec: Vec<i64> = self.desktop.selected_cards.iter().copied().collect();
        let selected_notes_vec: Vec<i64> = self.desktop.selected_notes.iter().copied().collect();

        let results_pane = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(selected_count > 0, |el| {
                let sc1 = selected_cards_vec.clone();
                let sc2 = selected_cards_vec.clone();
                let sc3 = selected_cards_vec.clone();
                let sc4 = selected_cards_vec.clone();
                let sc5 = selected_cards_vec.clone();
                let sn1 = selected_notes_vec.clone();
                let sn2 = selected_notes_vec.clone();
                let sn3 = selected_notes_vec.clone();
                el.child(
                    div()
                        .px(px(10.))
                        .py(px(6.))
                        .flex()
                        .flex_wrap()
                        .gap(px(5.))
                        .items_center()
                        .bg(rgb(colors.toolbar))
                        .border_b_1()
                        .border_color(rgb(colors.border))
                        .child(label(format!("{selected_count} selected:"), colors))
                        .when(!sc1.is_empty(), |b| {
                            let sc_flag = sc1.clone();
                            let sc_repo = sc1.clone();
                            let sc_info = sc1[0];
                            b.child(control("bulk-susp", "Suspend", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.submit(Request::SuspendCards(sc1.clone()), window, cx);
                                }),
                            ))
                            .child(control("bulk-unsusp", "Unsuspend", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.submit(Request::UnsuspendCards(sc2.clone()), window, cx);
                                }),
                            ))
                            .child(control("bulk-bury", "Bury", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.submit(Request::BuryCards(sc3.clone()), window, cx);
                                }),
                            ))
                            .child(control("bulk-due", "Set Due", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    let input =
                                        cx.new(|cx| TextInput::new("0".into(), "Days", cx));
                                    input.read(cx).focus(window);
                                    this.desktop.set_due_modal = Some((sc4.clone(), input));
                                    cx.notify();
                                }),
                            ))
                            .child(control("bulk-forget", "Forget", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.submit(
                                        Request::ForgetCards(sc5.clone(), false),
                                        window,
                                        cx,
                                    );
                                }),
                            ))
                            .child(control("bulk-repo", "Reposition", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    let start = cx.new(|cx| TextInput::new("0".into(), "Start", cx));
                                    let step = cx.new(|cx| TextInput::new("1".into(), "Step", cx));
                                    start.read(cx).focus(window);
                                    this.desktop.reposition_modal = Some(RepositionModalState {
                                        card_ids: sc_repo.clone(),
                                        start,
                                        step,
                                        randomize: false,
                                        shift: true,
                                        validation_error: None,
                                    });
                                    cx.notify();
                                }),
                            ))
                            .child(control("bulk-flag", "Flag ▾", colors, self.desktop.flag_menu).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    let _ = &sc_flag;
                                    this.desktop.flag_menu = !this.desktop.flag_menu;
                                    cx.notify();
                                }),
                            ))
                            .child(control("bulk-info", "Info", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.open_card_info(sc_info, window, cx);
                                }),
                            ))
                            .child(
                                control(
                                    "bulk-deck",
                                    "Move Deck",
                                    colors,
                                    self.desktop.browse_deck_picker,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.desktop.browse_deck_picker =
                                        !this.desktop.browse_deck_picker;
                                    cx.notify();
                                })),
                            )
                        })
                        .when(!sn1.is_empty(), |b| {
                            let sn_add_tag = sn1.clone();
                            let sn_rem_tag = sn1.clone();
                            let sn_fr = sn1.clone();
                            let sn_nt = sn1.clone();
                            let sc_exp = selected_cards_vec.clone();
                            b.child(control("bulk-bury-notes", "Bury Notes", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.submit(Request::BuryNotes(sn3.clone()), window, cx);
                                }),
                            ))
                            .when(!sc_exp.is_empty(), |b| {
                                b.child(control("bulk-export", "Export .apkg", colors, false).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.export_selected_apkg(sc_exp.clone(), window, cx);
                                    }),
                                ))
                            })
                            .child(control("bulk-mark", "Mark", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.submit(Request::ToggleMark(sn1.clone()), window, cx);
                                }),
                            ))
                            .child(control("bulk-add-tags", "+Tags", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    let tags = cx.new(|cx| TextInput::new(String::new(), "Tags (space-separated)", cx));
                                    tags.read(cx).focus(window);
                                    this.desktop.bulk_tags_modal = Some(BulkTagsModalState {
                                        note_ids: sn_add_tag.clone(),
                                        is_remove: false,
                                        tags,
                                    });
                                    cx.notify();
                                }),
                            ))
                            .child(control("bulk-rem-tags", "-Tags", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    let tags = cx.new(|cx| TextInput::new(String::new(), "Tags (space-separated)", cx));
                                    tags.read(cx).focus(window);
                                    this.desktop.bulk_tags_modal = Some(BulkTagsModalState {
                                        note_ids: sn_rem_tag.clone(),
                                        is_remove: true,
                                        tags,
                                    });
                                    cx.notify();
                                }),
                            ))
                            .child(control("bulk-find-rep", "Find & Replace", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    let search = cx.new(|cx| TextInput::new(String::new(), "Find text", cx));
                                    let replace = cx.new(|cx| TextInput::new(String::new(), "Replace with", cx));
                                    let field = cx.new(|cx| TextInput::new(String::new(), "Field (blank = all)", cx));
                                    search.read(cx).focus(window);
                                    this.desktop.find_replace_modal = Some(FindReplaceModalState {
                                        note_ids: sn_fr.clone(),
                                        search,
                                        replace,
                                        field,
                                    });
                                    cx.notify();
                                }),
                            ))
                            .child(control("bulk-ch-nt", "Note Type", colors, false).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    let sel = this.desktop.models.first().map(|m| m.id);
                                    this.desktop.change_notetype_modal = Some(ChangeNotetypeModalState {
                                        note_ids: sn_nt.clone(),
                                        selected_id: sel,
                                    });
                                    cx.notify();
                                }),
                            ))
                            .child(control("bulk-del", "Delete", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.submit(Request::RemoveNotes(sn2.clone()), window, cx);
                                    this.desktop.selected_cards.clear();
                                    this.desktop.selected_notes.clear();
                                    this.desktop.note = None;
                                }),
                            ))
                        })
                        .child(control("bulk-clear", "Clear", colors, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.desktop.selected_cards.clear();
                                this.desktop.selected_notes.clear();
                                this.desktop.browse_deck_picker = false;
                                cx.notify();
                            }),
                        )),
                )
            })
            .when(
                self.desktop.browse_deck_picker && !selected_cards_vec.is_empty(),
                |el| {
                    let sc = selected_cards_vec.clone();
                    let decks: Vec<(i64, String)> = self
                        .view
                        .as_ref()
                        .map(|v| v.decks.iter().map(|d| (d.id, d.name.clone())).collect())
                        .unwrap_or_default();
                    el.child(
                        div()
                            .px(px(10.))
                            .py(px(6.))
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .bg(rgb(colors.alternate))
                            .border_b_1()
                            .border_color(rgb(colors.border))
                            .child(label("Move to deck:", colors))
                            .children(decks.into_iter().map(|(did, dname)| {
                                let cards = sc.clone();
                                control(("move-to-deck", did as usize), dname, colors, false)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.desktop.browse_deck_picker = false;
                                        this.submit(
                                            Request::SetDeck(cards.clone(), did),
                                            window,
                                            cx,
                                        );
                                    }))
                            })),
                    )
                },
            )
            .child(
                div()
                    .h(px(29.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .bg(rgb(colors.toolbar))
                    .border_b_1()
                    .border_color(rgb(colors.border))
                    .child(
                        div()
                            .id("browse-sel-all")
                            .w(px(20.))
                            .text_center()
                            .cursor_pointer()
                            .text_color(rgb(colors.subdued))
                            .child("☑")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(page) = &this.desktop.results {
                                    for r in &page.rows {
                                        if mode == BrowseMode::Cards {
                                            this.desktop.selected_cards.insert(r.key);
                                        }
                                        this.desktop.selected_notes.insert(r.note_id);
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(sort_header("sort-field", "Sort Field", BrowseSortColumn::SortField)),
                    )
                    .child(div().w(px(58.)).child(label("State", colors)))
                    .child(
                        div()
                            .w(px(46.))
                            .child(sort_header("sort-ivl", "Ivl", BrowseSortColumn::Interval)),
                    )
                    .child(div().w(px(150.)).child(if mode == BrowseMode::Cards {
                        sort_header("sort-deck", "Deck", BrowseSortColumn::Deck)
                    } else {
                        sort_header("sort-tags", "Tags", BrowseSortColumn::Tags)
                    })),
            )
            .child(if count == 0 {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .child(div().font_weight(FontWeight::MEDIUM).child("No matching results"))
                    .child(label("Try a different search query or filter in the sidebar.", colors))
                    .into_any_element()
            } else {
                rows.into_any_element()
            })
            .child(
                div()
                    .h(px(36.))
                    .flex_none()
                    .px(px(10.))
                    .flex()
                    .justify_between()
                    .items_center()
                    .bg(rgb(colors.toolbar))
                    .child(label(
                        if total == 0 {
                            "0 results".into()
                        } else {
                            format!("{}–{} of {total}", offset + 1, offset + count)
                        },
                        colors,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(control("previous", "Previous", colors, false).when(
                                offset > 0,
                                |el| {
                                    el.on_click(cx.listener(|this, _, window, cx| {
                                        this.desktop.offset =
                                            this.desktop.offset.saturating_sub(BrowsePage::SIZE);
                                        this.search(window, cx);
                                    }))
                                },
                            ))
                            .child(control("next", "Next", colors, false).when(
                                offset + count < total,
                                |el| {
                                    el.on_click(cx.listener(|this, _, window, cx| {
                                        this.desktop.offset += BrowsePage::SIZE;
                                        this.search(window, cx);
                                    }))
                                },
                            )),
                    ),
            )
            .children(
                self.desktop
                    .note
                    .and(self.desktop.model.as_ref())
                    .map(|model| {
                        div()
                            .id("browser-editor")
                            .max_h(px(260.))
                            .w_full()
                            .overflow_y_scroll()
                            .border_t_1()
                            .border_color(rgb(colors.border))
                            .bg(rgb(colors.surface))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .p(px(10.))
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(label(model.name.clone(), colors))
                                            .child(
                                                control(
                                                    "edit-toggle-model",
                                                    "Change Note Type ▾",
                                                    colors,
                                                    self.desktop.add_model_open,
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.desktop.add_model_open =
                                                        !this.desktop.add_model_open;
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                                    .when(self.desktop.add_model_open, |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(4.))
                                                .children(self.desktop.models.iter().cloned().map(
                                                    |m| {
                                                        let active = m.id == model.id;
                                                        control(
                                                            ("edit-nt", m.id as usize),
                                                            m.name.clone(),
                                                            colors,
                                                            active,
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                let fields = this
                                                                    .desktop
                                                                    .fields
                                                                    .iter()
                                                                    .map(|f| f.read(cx).value())
                                                                    .collect();
                                                                let tags = this
                                                                    .desktop
                                                                    .tags
                                                                    .read(cx)
                                                                    .value();
                                                                this.set_model(
                                                                    m.clone(),
                                                                    fields,
                                                                    tags,
                                                                    cx,
                                                                );
                                                                this.desktop.add_model_open = false;
                                                                cx.notify();
                                                            },
                                                        ))
                                                    },
                                                )),
                                        )
                                    })
                                    .child(self.note_fields(colors))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .gap(px(6.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap(px(6.))
                                                    .child(
                                                        control(
                                                            "attach-media-edit",
                                                            "Attach Media…",
                                                            colors,
                                                            false,
                                                        )
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.attach_media_to_field(window, cx)
                                                        })),
                                                    )
                                                    .child(
                                                        control(
                                                            "preview-note-edit",
                                                            "Preview",
                                                            colors,
                                                            false,
                                                        )
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let front = this
                                                                .desktop
                                                                .fields
                                                                .first()
                                                                .map(|f| anki_text(&f.read(cx).value()))
                                                                .unwrap_or_default();
                                                            let back = this
                                                                .desktop
                                                                .fields
                                                                .get(1)
                                                                .map(|f| anki_text(&f.read(cx).value()))
                                                                .unwrap_or_default();
                                                            this.desktop.browse_preview = Some((front, back));
                                                            cx.notify();
                                                        })),
                                                    ),
                                            )
                                            .child(
                                                control("save-note", "Save Note", colors, true)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.save_note(true, window, cx)
                                                    })),
                                            ),
                                    ),
                            )
                    }),
            );
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(colors.surface_glass())
            .child(
                div()
                    .h(px(50.))
                    .px(px(14.))
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .bg(colors.window_glass())
                    .border_b_1()
                    .border_color(colors.hairline())
                    .child(
                        control(
                            "browse-mode",
                            if mode == BrowseMode::Cards {
                                "Cards"
                            } else {
                                "Notes"
                            },
                            colors,
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.desktop.mode = if this.desktop.mode == BrowseMode::Cards {
                                BrowseMode::Notes
                            } else {
                                BrowseMode::Cards
                            };
                            this.desktop.offset = 0;
                            this.search(window, cx);
                        })),
                    )
                    .child(div().flex_1().min_w_0().child(self.desktop.query.clone()))
                    .child(
                        primary_control("search", "Search", colors).on_click(cx.listener(
                            |this, _, window, cx| {
                                this.desktop.offset = 0;
                                this.search(window, cx);
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(filter)
                    .child(results_pane),
            )
    }

    fn update_deck_filters(&mut self) {
        let Some(view) = &self.view else { return };
        if self
            .desktop
            .cached_deck_filters_snapshot
            .as_ref()
            .is_some_and(|old| std::sync::Arc::ptr_eq(old, &view.decks))
        {
            return;
        }
        self.desktop.cached_deck_filters_snapshot = Some(view.decks.clone());
        self.desktop.cached_deck_filters = std::iter::once(("All Decks".to_owned(), String::new()))
            .chain(view.decks.iter().map(|d| {
                (
                    d.name.clone(),
                    format!("deck:\"{}\"", d.name.replace('"', "\\\"")),
                )
            }))
            .collect();
    }

    fn statistics(&mut self, colors: Palette, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        self.update_deck_filters();
        let Some(stats) = self.desktop.stats.as_ref() else {
            return centered("Statistics", "Loading collection statistics…", colors)
                .id("stats-loading");
        };
        let summary = self.desktop.stats_summary.as_ref();
        let today = stats.today.as_ref().cloned().unwrap_or_default();
        let seconds = today.answer_millis / 1000;
        let correct =
            (today.correct_count as f32 / today.answer_count.max(1) as f32 * 100.).round();
        let day_window = if self.desktop.stats_days == 0 {
            365
        } else {
            self.desktop.stats_days as i32
        };
        let days: Vec<_> = (0..day_window)
            .map(|day| {
                (
                    day,
                    stats
                        .future_due
                        .as_ref()
                        .and_then(|graph| graph.future_due.get(&day))
                        .copied()
                        .unwrap_or(0),
                )
            })
            .collect();
        let maximum = days.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
        let chart_key = format!("{}:{}", self.desktop.stats_days, self.desktop.stats_query);
        let pill_idx = [(30, 0usize), (90, 1), (365, 2), (0, 3)]
            .into_iter()
            .find(|(d, _)| *d == self.desktop.stats_days)
            .map_or(0, |(_, idx)| idx);
        self.desktop.stats_pill_spring.set_target(pill_idx as f32);
        let pill_x = self.desktop.stats_pill_spring.value;
        let deck_filters = self.desktop.cached_deck_filters.clone();
        div()
            .id("stats-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .justify_center()
            .p(px(20.))
            .child(
                div()
                    .w_full()
                    .max_w(px(860.))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(heading("Statistics"))
                            .child(
                                div()
                                    .relative()
                                    .w(px(232.))
                                    .h(px(34.))
                                    .rounded_full()
                                    .bg(colors.card_bg())
                                    .border_1()
                                    .border_color(colors.hairline())
                                    .p(px(3.))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(3.))
                                            .left(px(3.0 + pill_x * 56.5))
                                            .w(px(56.5))
                                            .h(px(26.))
                                            .rounded_full()
                                            .bg(colors.pill_active())
                                            .border_1()
                                            .border_color(colors.accent_tint()),
                                    )
                                    .children(
                                        [(30, "30d"), (90, "90d"), (365, "365d"), (0, "All")].map(
                                            |(d, lbl)| {
                                                let active = self.desktop.stats_days == d;
                                                div()
                                                    .id(("stats-days", d as usize))
                                                    .relative()
                                                    .flex_1()
                                                    .h(px(26.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .text_size(px(12.))
                                                    .font_weight(if active {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(rgb(if active {
                                                        colors.accent
                                                    } else {
                                                        colors.text
                                                    }))
                                                    .child(lbl)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.desktop.stats_days = d;
                                                            this.load_stats(window, cx);
                                                        },
                                                    ))
                                            },
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_wrap()
                            .gap(px(5.))
                            .children(
                            deck_filters.into_iter().enumerate().map(|(idx, (name, q))| {
                                let active = self.desktop.stats_query == q;
                                control(("stats-deck", idx), name, colors, active).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.desktop.stats_query = q.clone();
                                        this.load_stats(window, cx);
                                    }),
                                )
                            }),
                        ),
                    )
                    .child(
                        glass_card(colors)
                            .flex_none()
                            .p(px(14.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(heading("Today"))
                            .child(format!(
                                "Studied {} cards in {seconds} seconds",
                                today.answer_count
                            ))
                            .child(
                                div()
                                    .text_color(rgb(colors.subdued))
                                    .child(format!(
                                        "{correct:.0}% correct · {} learning · {} review · {} relearning",
                                        today.learn_count, today.review_count, today.relearn_count
                                    )),
                            ),
                    )
                    .when_some(summary, |el, s| {
                        let young_tot = s.true_retention_young_passed + s.true_retention_young_failed;
                        let mat_tot = s.true_retention_mature_passed + s.true_retention_mature_failed;
                        let young_pct = if young_tot > 0 {
                            format!(
                                "{:.1}%",
                                s.true_retention_young_passed as f32 / young_tot as f32 * 100.
                            )
                        } else {
                            "-".into()
                        };
                        let mat_pct = if mat_tot > 0 {
                            format!(
                                "{:.1}%",
                                s.true_retention_mature_passed as f32 / mat_tot as f32 * 100.
                            )
                        } else {
                            "-".into()
                        };
                        let rev_max = s.reviews_by_day.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                        let added_max = s.added_by_day.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                        let time_max = s.time_by_day.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                        let ease_max = s.ease_counts.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                        let ivl_max = s.intervals.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                        let hr_max = s.hourly_counts.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                        let cal_max = s.calendar.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                        let fmt_ab = |v: &[u32]| {
                            let tot: u32 = v.iter().sum();
                            if tot == 0 || v.len() < 4 {
                                "0 reviews".to_owned()
                            } else {
                                format!(
                                    "Again {} · Hard {} · Good {} · Easy {}",
                                    v[0], v[1], v[2], v[3]
                                )
                            }
                        };
                        el.child(
                            div()
                                .flex_none()
                                .border_t_1()
                                .border_color(rgb(colors.border))
                                .pt(px(14.))
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(heading("Card Counts & Retention"))
                                .child(format!(
                                    "New: {} · Learning: {} · Young: {} · Mature: {} · Suspended: {} · Buried: {}",
                                    s.card_counts_new,
                                    s.card_counts_learning,
                                    s.card_counts_young,
                                    s.card_counts_mature,
                                    s.card_counts_suspended,
                                    s.card_counts_buried
                                ))
                                .child(format!(
                                    "True Retention — Young: {young_pct} ({}/{}) · Mature: {mat_pct} ({}/{}) · Avg Ease: {:.0}% · Avg Retrievability: {:.1}%",
                                    s.true_retention_young_passed,
                                    young_tot,
                                    s.true_retention_mature_passed,
                                    mat_tot,
                                    s.average_ease * 100.,
                                    s.average_retrievability * 100.
                                )),
                        )
                        .child(
                            div()
                                .flex_none()
                                .border_t_1()
                                .border_color(rgb(colors.border))
                                .pt(px(14.))
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(heading("Answer Buttons"))
                                .child(label(format!("Learning: {}", fmt_ab(&s.answer_buttons_learning)), colors))
                                .child(label(format!("Young: {}", fmt_ab(&s.answer_buttons_young)), colors))
                                .child(label(format!("Mature: {}", fmt_ab(&s.answer_buttons_mature)), colors)),
                        )
                        .when(!s.calendar.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .pt(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(heading("Activity Calendar"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap(px(3.))
                                            .children(s.calendar.iter().rev().take(140).rev().map(|(_, c)| {
                                                let alpha = if *c == 0 {
                                                    0.12
                                                } else {
                                                    (0.25 + (*c as f32 / cal_max as f32) * 0.75).min(1.0)
                                                };
                                                div()
                                                    .w(px(10.))
                                                    .h(px(10.))
                                                    .rounded(px(2.))
                                                    .bg(rgb(colors.accent))
                                                    .opacity(alpha)
                                            })),
                                    ),
                            )
                        })
                        .when(!s.reviews_by_day.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .pt(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(heading("Review History"))
                                    .child(bar_chart(
                                        SharedString::from(format!("chart-rev-{chart_key}")),
                                        s.reviews_by_day.iter().map(|(_, c)| *c).collect(),
                                        rev_max,
                                        rgb(colors.due),
                                        colors,
                                    )),
                            )
                        })
                        .when(!s.time_by_day.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .pt(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(heading("Study Time (seconds/day)"))
                                    .child(bar_chart(
                                        SharedString::from(format!("chart-time-{chart_key}")),
                                        s.time_by_day.iter().map(|(_, c)| *c).collect(),
                                        time_max,
                                        colors.green(),
                                        colors,
                                    )),
                            )
                        })
                        .when(!s.added_by_day.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .pt(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(heading("Added Cards"))
                                    .child(bar_chart(
                                        SharedString::from(format!("chart-added-{chart_key}")),
                                        s.added_by_day.iter().map(|(_, c)| *c).collect(),
                                        added_max,
                                        colors.orange(),
                                        colors,
                                    )),
                            )
                        })
                        .when(!s.ease_counts.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .pt(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(heading("Card Ease Distribution"))
                                    .child(bar_chart(
                                        SharedString::from(format!("chart-ease-{chart_key}")),
                                        s.ease_counts.iter().map(|(_, c)| *c).collect(),
                                        ease_max,
                                        rgb(colors.accent),
                                        colors,
                                    )),
                            )
                        })
                        .when(!s.intervals.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .pt(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(heading("Review Intervals"))
                                    .child(bar_chart(
                                        SharedString::from(format!("chart-ivl-{chart_key}")),
                                        s.intervals.iter().take(40).map(|(_, c)| *c).collect(),
                                        ivl_max,
                                        rgb(colors.new),
                                        colors,
                                    )),
                            )
                        })
                        .when(!s.hourly_counts.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .pt(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(heading("Hourly Breakdown"))
                                    .child(bar_chart(
                                        SharedString::from(format!("chart-hr-{chart_key}")),
                                        s.hourly_counts.iter().map(|(_, c)| *c).collect(),
                                        hr_max,
                                        rgb(colors.learning),
                                        colors,
                                    )),
                            )
                        })
                    })
                    .child(
                        div()
                            .flex_none()
                            .border_t_1()
                            .border_color(rgb(colors.border))
                            .pt(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(heading("Future Due"))
                            .child(bar_chart(
                                SharedString::from(format!("chart-due-{chart_key}")),
                                days.iter().map(|(_, c)| *c).collect(),
                                maximum,
                                rgb(colors.accent),
                                colors,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .child(label("Today", colors))
                                    .child(label(format!("{day_window} days"), colors)),
                            ),
                    ),
            )
    }

    fn sync_screen(&self, colors: Palette, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        div()
            .id("sync-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .child(
            glass_card(colors)
                .w(px(420.))
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(heading("AnkiWeb Sync"))
                .when(self.desktop.sync_signed_in, |el| {
                    el.child(
                        div()
                            .rounded(px(10.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .px(px(12.))
                            .py(px(8.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(label("Signed in to AnkiWeb", colors))
                            .child(control("sync-logout", "Sign Out", colors, false).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.read(
                                        window,
                                        cx,
                                        |study| study.logout_sync(),
                                        |this, res, _, _| match res {
                                            Ok(()) => {
                                                this.desktop.sync_signed_in = false;
                                                this.desktop.full_sync_prompt = false;
                                            }
                                            Err(e) => this.error = Some(e.to_string()),
                                        },
                                    );
                                }),
                            )),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(label("Email", colors))
                        .child(self.desktop.sync_email.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(label("Password", colors))
                        .child(self.desktop.sync_password.clone()),
                )
                .child(
                    control(
                        "sync-media",
                        if self.desktop.sync_media {
                            "✓ Sync media"
                        } else {
                            "Sync media"
                        },
                        colors,
                        self.desktop.sync_media,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.desktop.sync_media = !this.desktop.sync_media;
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .pt(px(4.))
                        .flex()
                        .gap(px(8.))
                        .child(
                            primary_control(
                                "sync-sign-in",
                                if self.busy {
                                    "Syncing…"
                                } else {
                                    "Sign In and Sync"
                                },
                                colors,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    let email = this.desktop.sync_email.read(cx).value();
                                    let password = this.desktop.sync_password.read(cx).value();
                                    if this.busy || email.trim().is_empty() || password.is_empty() {
                                        return;
                                    }
                                    this.desktop
                                        .sync_password
                                        .update(cx, |field, cx| field.set_value(String::new(), cx));
                                    this.submit(
                                        Request::Sync(
                                            Some((email.trim().to_owned(), password)),
                                            this.desktop.sync_media,
                                        ),
                                        window,
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(control("sync-now", "Sync Again", colors, false).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.submit(
                                    Request::Sync(None, this.desktop.sync_media),
                                    window,
                                    cx,
                                )
                            }),
                        )),
                )
                .when(self.desktop.full_sync_prompt, |el| {
                    el.child(
                        div()
                            .mt(px(4.))
                            .p(px(12.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.red())
                            .rounded(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(label(
                                "Full sync required. Choose which collection to keep:",
                                colors,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        control("full-upload", "Upload to AnkiWeb", colors, false)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.submit(
                                                    Request::FullUpload(this.desktop.sync_media),
                                                    window,
                                                    cx,
                                                )
                                            })),
                                    )
                                    .child(
                                        control(
                                            "full-download",
                                            "Download from AnkiWeb",
                                            colors,
                                            false,
                                        )
                                        .on_click(cx.listener(
                                            |this, _, window, cx| {
                                                this.submit(
                                                    Request::FullDownload(this.desktop.sync_media),
                                                    window,
                                                    cx,
                                                )
                                            },
                                        )),
                                    ),
                            ),
                    )
                }),
        )
    }

    fn preferences(&mut self, colors: Palette, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let theme_idx = Theme::ALL
            .iter()
            .position(|t| *t == self.desktop.theme)
            .unwrap_or(0);
        self.desktop.pref_theme_spring.set_target(theme_idx as f32);
        let theme_x = self.desktop.pref_theme_spring.value;
        let theme_count = Theme::ALL.len().max(1) as f32;
        div()
            .id("prefs-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .child(
                glass_card(colors)
                    .w(px(520.))
                    .p(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(heading("Preferences"))
                    .child(
                        div()
                            .rounded(px(12.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .p(px(14.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(label("Appearance", colors))
                            .child(
                                div()
                                    .relative()
                                    .h(px(36.))
                                    .rounded_full()
                                    .bg(colors.card_bg())
                                    .border_1()
                                    .border_color(colors.hairline())
                                    .p(px(4.))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(4.))
                                            .left(px(4.0 + theme_x * (434.0 / theme_count)))
                                            .w(px(434.0 / theme_count))
                                            .h(px(26.))
                                            .rounded_full()
                                            .bg(colors.pill_active())
                                            .border_1()
                                            .border_color(colors.accent_tint()),
                                    )
                                    .children(Theme::ALL.map(|theme| {
                                        let active = self.desktop.theme == theme;
                                        div()
                                            .id(theme.key())
                                            .relative()
                                            .flex_1()
                                            .h(px(26.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(rgb(if active {
                                                colors.accent
                                            } else {
                                                colors.text
                                            }))
                                            .child(theme.label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                match theme.apply(&this.desktop.folder) {
                                                    Ok(palette) => {
                                                        cx.set_global(palette);
                                                        this.desktop.theme = theme;
                                                        this.error = None;
                                                        crate::macos_bridge::haptic_alignment();
                                                        cx.notify();
                                                    }
                                                    Err(error) => {
                                                        this.error = Some(format!("{error:#}"));
                                                        cx.notify();
                                                    }
                                                }
                                            }))
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(colors.subdued))
                                    .child("Custom loads theme.json from Tempo’s data folder."),
                            ),
                    )
                    .child(
                        div()
                            .rounded(px(12.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .p(px(14.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(label("Audio Playback", colors))
                            .child(
                                control(
                                    "pref-autoplay",
                                    if self.desktop.autoplay {
                                        "✓ Autoplay on show/flip"
                                    } else {
                                        "Autoplay on show/flip"
                                    },
                                    colors,
                                    self.desktop.autoplay,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.desktop.autoplay = !this.desktop.autoplay;
                                    save_prefs(
                                        &this.desktop.folder,
                                        &Prefs {
                                            autoplay: this.desktop.autoplay,
                                            mcp_enabled: this.desktop.mcp_enabled,
                                            mcp_port: this.desktop.mcp_port,
                                        },
                                    );
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(self.preferences_mcp_section(colors, cx))
                    .child(
                        div()
                            .rounded(px(12.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .p(px(14.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(label("Maintenance & Media", colors))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(
                                        control("pref-check-db", "Check Database", colors, false)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.read(
                                                    window,
                                                    cx,
                                                    StudySession::check_database,
                                                    |this, res, _, _| match res {
                                                        Ok(msgs) => {
                                                            this.desktop.db_check_result = Some(msgs)
                                                        }
                                                        Err(e) => this.error = Some(e.to_string()),
                                                    },
                                                );
                                            })),
                                    )
                                    .child(
                                        control("pref-backup", "Create Backup", colors, false)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let dir = this.desktop.folder.join("backups");
                                                this.read(
                                                    window,
                                                    cx,
                                                    move |study| {
                                                        std::fs::create_dir_all(&dir)?;
                                                        study.create_backup(&dir, true)
                                                    },
                                                    |this, res, _, _| match res {
                                                        Ok(created) => {
                                                            this.desktop.backup_status = Some(
                                                                if created {
                                                                    "Backup created in Tempo/backups."
                                                                        .into()
                                                                } else {
                                                                    "Backup skipped (already up to date)."
                                                                        .into()
                                                                },
                                                            )
                                                        }
                                                        Err(e) => this.error = Some(e.to_string()),
                                                    },
                                                );
                                            })),
                                    )
                                    .child(
                                        control(
                                            "check-unused-media",
                                            "Check Unused Media",
                                            colors,
                                            false,
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.read(
                                                window,
                                                cx,
                                                StudySession::unused_media,
                                                |this, res, _, _| match res {
                                                    Ok(files) => {
                                                        this.desktop.unused_media = Some(files)
                                                    }
                                                    Err(e) => this.error = Some(e.to_string()),
                                                },
                                            );
                                        })),
                                    )
                                    .when_some(self.desktop.unused_media.as_ref(), |el, files| {
                                        let count = files.len();
                                        let to_trash = files.clone();
                                        el.when(count > 0, |el| {
                                            el.child(
                                                control(
                                                    "trash-unused-media",
                                                    format!("Trash {count} Unused"),
                                                    colors,
                                                    false,
                                                )
                                                .text_color(colors.red())
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        let f = to_trash.clone();
                                                        this.read(
                                                            window,
                                                            cx,
                                                            move |study| study.trash_media(&f),
                                                            |this, res, _, _| match res {
                                                                Ok(()) => {
                                                                    this.desktop.unused_media =
                                                                        Some(vec![])
                                                                }
                                                                Err(e) => {
                                                                    this.error = Some(e.to_string())
                                                                }
                                                            },
                                                        );
                                                    },
                                                )),
                                            )
                                        })
                                    }),
                            )
                            .when_some(self.desktop.db_check_result.as_ref(), |el, msgs| {
                                el.child(label(
                                    if msgs.is_empty() {
                                        "Database check passed with no issues.".into()
                                    } else {
                                        msgs.join(" · ")
                                    },
                                    colors,
                                ))
                            })
                            .when_some(self.desktop.backup_status.as_ref(), |el, status| {
                                el.child(label(status.clone(), colors))
                            })
                            .when_some(self.desktop.unused_media.as_ref(), |el, files| {
                                el.child(label(
                                    if files.is_empty() {
                                        "No unused media files found.".into()
                                    } else {
                                        format!(
                                            "{} unused file(s): {}",
                                            files.len(),
                                            files
                                                .iter()
                                                .take(5)
                                                .cloned()
                                                .collect::<Vec<_>>()
                                                .join(", ")
                                        )
                                    },
                                    colors,
                                ))
                            }),
                    ),
            )
    }

    fn toggle_mcp_server(&mut self) {
        self.desktop.mcp_enabled = !self.desktop.mcp_enabled;
        save_prefs(
            &self.desktop.folder,
            &Prefs {
                autoplay: self.desktop.autoplay,
                mcp_enabled: self.desktop.mcp_enabled,
                mcp_port: self.desktop.mcp_port,
            },
        );
        if self.desktop.mcp_enabled {
            self.mcp_server = Some(crate::mcp_server::McpServer::start(
                self.desktop.mcp_port,
                self.worker.handle(),
            ));
        } else if let Some(mut server) = self.mcp_server.take() {
            server.stop();
        }
    }

    fn preferences_mcp_section(&mut self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let port = self.desktop.mcp_port;
        let endpoint = crate::mcp_server::mcp_endpoint_url(port);
        let status = self
            .mcp_server
            .as_ref()
            .map(|s| s.status().clone())
            .unwrap_or(crate::mcp_server::McpServerStatus::Stopped);

        let (status_label, status_color) = match &status {
            crate::mcp_server::McpServerStatus::Running(p) => (
                format!("Running on port {p}"),
                gpui::Hsla::from(rgb(colors.accent)),
            ),
            crate::mcp_server::McpServerStatus::Stopped => {
                ("Stopped".to_owned(), gpui::Hsla::from(rgb(colors.subdued)))
            }
            crate::mcp_server::McpServerStatus::Error(err) => {
                (format!("Port error: {err}"), colors.red())
            }
        };

        div()
            .rounded(px(12.))
            .bg(colors.elevated_bg())
            .border_1()
            .border_color(colors.hairline())
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("Built-in MCP Server", colors))
                    .child(
                        control(
                            "pref-mcp-toggle",
                            if self.desktop.mcp_enabled {
                                "✓ Enabled"
                            } else {
                                "Enable MCP Server"
                            },
                            colors,
                            self.desktop.mcp_enabled,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_mcp_server();
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(colors.text))
                            .child(endpoint.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(status_color)
                            .child(status_label),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        control(
                            "pref-mcp-copy-url",
                            if self.desktop.mcp_copied == Some("url") {
                                "✓ Copied Endpoint"
                            } else {
                                "Copy Endpoint"
                            },
                            colors,
                            self.desktop.mcp_copied == Some("url"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                crate::mcp_server::mcp_endpoint_url(this.desktop.mcp_port),
                            ));
                            this.desktop.mcp_copied = Some("url");
                            cx.notify();
                        })),
                    )
                    .child(
                        control(
                            "pref-mcp-copy-config",
                            if self.desktop.mcp_copied == Some("config") {
                                "✓ Copied MCP Config"
                            } else {
                                "Copy MCP Config"
                            },
                            colors,
                            self.desktop.mcp_copied == Some("config"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                crate::mcp_server::mcp_config_json(this.desktop.mcp_port),
                            ));
                            this.desktop.mcp_copied = Some("config");
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(colors.subdued))
                    .child("Connect Claude Desktop, Cursor, or Antigravity via HTTP or `tempo --mcp`."),
            )
    }

    fn active_modal(&self, colors: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some((cards, input)) = &self.desktop.set_due_modal {
            let cards = cards.clone();
            let input_read = input.clone();
            return Some(
                modal_backdrop(
                    "Set Due Date",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(label("Days from today (e.g. 0, 1, 1-7):", colors))
                        .child(input.clone())
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .child(control("due-cancel", "Cancel", colors, false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.desktop.set_due_modal = None;
                                        cx.notify();
                                    }),
                                ))
                                .child(control("due-save", "Set Due", colors, true).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        let days = input_read.read(cx).value();
                                        this.desktop.set_due_modal = None;
                                        this.submit(
                                            Request::SetDueDate(cards.clone(), days),
                                            window,
                                            cx,
                                        );
                                    }),
                                )),
                        ),
                    colors,
                    cx.listener(|this, _, _, cx| {
                        this.desktop.set_due_modal = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if self.desktop.flag_menu {
            let is_browse =
                self.desktop.screen == Screen::Browse && !self.desktop.selected_cards.is_empty();
            let browse_cards: Vec<i64> = self.desktop.selected_cards.iter().copied().collect();
            return Some(
                modal_backdrop(
                    "Set Card Flag",
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(
                            [
                                (0, "Clear"),
                                (1, "1 Red"),
                                (2, "2 Orange"),
                                (3, "3 Green"),
                                (4, "4 Blue"),
                                (5, "5 Pink"),
                                (6, "6 Turquoise"),
                                (7, "7 Purple"),
                            ]
                            .map(|(f, name)| {
                                let bc = browse_cards.clone();
                                control(("pick-flag", f as usize), name, colors, false).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        if is_browse {
                                            this.desktop.flag_menu = false;
                                            this.submit(
                                                Request::SetUserFlag(bc.clone(), f),
                                                window,
                                                cx,
                                            );
                                        } else {
                                            this.flag_current_card(f, window, cx);
                                        }
                                    }),
                                )
                            }),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.flag_menu = false;
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if self.desktop.review_edit
            && let Some(model) = &self.desktop.model
        {
            return Some(
                modal_backdrop(
                    "Edit Note",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(label(model.name.clone(), colors))
                        .child(self.note_fields(colors))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .child(
                                    control("rev-edit-attach", "Attach Media…", colors, false)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.attach_media_to_field(window, cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .child(
                                            control("rev-edit-cancel", "Cancel", colors, false)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.desktop.review_edit = false;
                                                    this.update_surface(window, cx);
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            control("rev-edit-save", "Save (⌘↵)", colors, true)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.desktop.review_edit = false;
                                                    this.update_surface(window, cx);
                                                    this.save_note(true, window, cx);
                                                })),
                                        ),
                                ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.review_edit = false;
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(info) = &self.desktop.card_info {
            return Some(
                modal_backdrop(
                    "Card Info",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(format!("Deck: {} · Note Type: {}", info.deck, info.notetype))
                        .child(format!(
                            "Card ID: {} · Note ID: {} · Type: {}",
                            info.card_id, info.note_id, info.card_type
                        ))
                        .child(format!(
                            "Interval: {}d · Ease: {}% · Reviews: {} · Lapses: {}",
                            info.interval,
                            info.ease / 10,
                            info.reviews,
                            info.lapses
                        ))
                        .child(format!(
                            "Avg Time: {:.1}s · Total Time: {:.1}s · Preset: {}",
                            info.average_secs, info.total_secs, info.preset
                        ))
                        .when(info.fsrs_enabled, |el| {
                            el.child(format!(
                                "FSRS — Stability: {:.2}d · Difficulty: {:.2} · Retrievability: {:.1}%",
                                info.stability.unwrap_or(0.),
                                info.difficulty.unwrap_or(0.),
                                info.fsrs_retrievability.unwrap_or(0.) * 100.
                            ))
                        })
                        .child(label(
                            format!("Review History ({} entries)", info.revlog.len()),
                            colors,
                        ))
                        .child(
                            div()
                                .id("card-info-revlog")
                                .max_h(px(140.))
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .children(info.revlog.iter().take(20).map(|r| {
                                    div().text_size(px(11.)).child(format!(
                                        "Rating {} · Ivl {}s · Ease {}% · {:.1}s",
                                        r.button_chosen,
                                        r.interval_secs,
                                        r.ease / 10,
                                        r.taken_secs
                                    ))
                                })),
                        ),
                    colors,
                    cx.listener(|this, _, _, cx| {
                        this.desktop.card_info = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some((deck_id, input)) = &self.desktop.deck_desc {
            let deck_id = *deck_id;
            let read = input.clone();
            return Some(
                modal_backdrop(
                    "Deck Description",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(input.clone())
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("save-desc", "Save", colors, true).on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        let desc = read.read(cx).value();
                                        this.desktop.deck_desc = None;
                                        this.submit(
                                            Request::SetDeckDescription(deck_id, desc),
                                            window,
                                            cx,
                                        );
                                    },
                                )),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, _, cx| {
                        this.desktop.deck_desc = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(fm) = &self.desktop.filtered_modal {
            let editing_id = fm.editing_id;
            let order = fm.order;
            let reschedule = fm.reschedule;
            let val_err = fm.validation_error.clone();
            return Some(
                modal_backdrop(
                    if editing_id.is_some() {
                        "Edit Filtered Deck"
                    } else {
                        "Create Filtered Deck"
                    },
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(label("Name", colors))
                        .child(fm.name.clone())
                        .child(label("Search", colors))
                        .child(fm.search.clone())
                        .child(label("Limit", colors))
                        .child(fm.limit.clone())
                        .child(label("Cards Selected By", colors))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(4.))
                                .children(
                                    [
                                        (0, "Oldest seen"),
                                        (1, "Random"),
                                        (2, "Increasing ivl"),
                                        (3, "Decreasing ivl"),
                                    ]
                                    .map(|(ord, lbl)| {
                                        control(("fd-ord", ord as usize), lbl, colors, order == ord)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(fm) =
                                                    this.desktop.filtered_modal.as_mut()
                                                {
                                                    fm.order = ord;
                                                    cx.notify();
                                                }
                                            }))
                                    }),
                                ),
                        )
                        .child(
                            control(
                                "fd-resched",
                                if reschedule {
                                    "✓ Reschedule cards based on my answers"
                                } else {
                                    "Reschedule cards based on my answers"
                                },
                                colors,
                                reschedule,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(fm) = this.desktop.filtered_modal.as_mut() {
                                    fm.reschedule = !fm.reschedule;
                                    cx.notify();
                                }
                            })),
                        )
                        .when_some(val_err, |el, msg| {
                            el.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.red())
                                    .child(msg),
                            )
                        })
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("fd-save", "Build", colors, true).on_click(cx.listener(
                                    |this, _, window, cx| this.submit_filtered_modal(window, cx),
                                )),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(opts) = &self.desktop.deck_options {
            let deck_id = opts.deck_id;
            let base = opts.options.clone();
            let tab = opts.tab;
            let fsrs = opts.options.fsrs_enabled;
            let preset_id = opts.options.preset_id;
            let par_in = opts.fsrs_params.clone();
            let pname_in = opts.preset_name.clone();
            let pname_ren = opts.preset_name.clone();
            let val_err = opts.validation_error.clone();
            return Some(
                modal_backdrop(
                    &format!("Deck Options — {}", base.preset_name),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .gap(px(4.))
                                .children(
                                    [(0, "Limits & Steps"), (1, "FSRS & Order"), (2, "Lapses & Timer")]
                                        .map(|(t_idx, lbl)| {
                                            control(
                                                ("opts-tab", t_idx),
                                                lbl,
                                                colors,
                                                tab == t_idx,
                                            )
                                            .flex_1()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(o) =
                                                    this.desktop.deck_options.as_mut()
                                                {
                                                    o.tab = t_idx;
                                                    cx.notify();
                                                }
                                            }))
                                        }),
                                ),
                        )
                        .when(tab == 0, |el| {
                            el.child(label("Preset", colors))
                                .child(
                                    div().flex().flex_wrap().gap(px(4.)).children(
                                        opts.presets.iter().map(|p| {
                                            let pid = p.id;
                                            control(
                                                ("preset", pid as usize),
                                                p.name.clone(),
                                                colors,
                                                pid == preset_id,
                                            )
                                            .on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.submit(
                                                        Request::AssignPreset(deck_id, pid),
                                                        window,
                                                        cx,
                                                    );
                                                    this.open_deck_options(deck_id, window, cx);
                                                },
                                            ))
                                        }),
                                    ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .items_center()
                                        .child(div().flex_1().child(opts.preset_name.clone()))
                                        .child(
                                            control("preset-new", "Clone", colors, false)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let name = pname_in.read(cx).value();
                                                    this.read(
                                                        window,
                                                        cx,
                                                        move |study| {
                                                            study.create_preset(
                                                                &name,
                                                                Some(preset_id),
                                                            )
                                                        },
                                                        move |this, res, window, cx| match res {
                                                            Ok(_) => this.open_deck_options(
                                                                deck_id, window, cx,
                                                            ),
                                                            Err(e) => {
                                                                this.error = Some(e.to_string())
                                                            }
                                                        },
                                                    );
                                                })),
                                        )
                                        .child(
                                            control("preset-ren", "Rename", colors, false)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let name = pname_ren.read(cx).value();
                                                    this.read(
                                                        window,
                                                        cx,
                                                        move |study| {
                                                            study.rename_preset(preset_id, &name)
                                                        },
                                                        move |this, res, window, cx| match res {
                                                            Ok(()) => this.open_deck_options(
                                                                deck_id, window, cx,
                                                            ),
                                                            Err(e) => {
                                                                this.error = Some(e.to_string())
                                                            }
                                                        },
                                                    );
                                                })),
                                        )
                                        .when(opts.presets.len() > 1, |el| {
                                            el.child(
                                                control("preset-del", "Delete", colors, false)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.read(
                                                                window,
                                                                cx,
                                                                move |study| {
                                                                    study.delete_preset(preset_id)
                                                                },
                                                                move |this, res, window, cx| {
                                                                    match res {
                                                                        Ok(()) => this
                                                                            .open_deck_options(
                                                                                deck_id, window, cx,
                                                                            ),
                                                                        Err(e) => {
                                                                            this.error =
                                                                                Some(e.to_string())
                                                                        }
                                                                    }
                                                                },
                                                            );
                                                        },
                                                    )),
                                            )
                                        }),
                                )
                                .child(label("New cards/day & Reviews/day", colors))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .child(div().flex_1().child(opts.new_per_day.clone()))
                                        .child(div().flex_1().child(opts.reviews_per_day.clone())),
                                )
                                .child(label("Learning steps & Relearning steps (minutes)", colors))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .child(div().flex_1().child(opts.learn_steps.clone()))
                                        .child(div().flex_1().child(opts.relearn_steps.clone())),
                                )
                        })
                        .when(tab == 1, |el| {
                            let par_out = par_in.clone();
                            el.child(
                                div()
                                    .flex()
                                    .gap(px(6.))
                                    .child(
                                        control(
                                            "opts-fsrs",
                                            if fsrs { "✓ FSRS Enabled" } else { "Enable FSRS" },
                                            colors,
                                            fsrs,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(o) = this.desktop.deck_options.as_mut() {
                                                o.options.fsrs_enabled = !o.options.fsrs_enabled;
                                                cx.notify();
                                            }
                                        })),
                                    )
                                    .when(fsrs, |el| {
                                        el.child(
                                            control(
                                                "opts-fsrs-resched",
                                                if base.fsrs_reschedule {
                                                    "✓ Reschedule on Save"
                                                } else {
                                                    "Reschedule on Save"
                                                },
                                                colors,
                                                base.fsrs_reschedule,
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(o) =
                                                    this.desktop.deck_options.as_mut()
                                                {
                                                    o.options.fsrs_reschedule =
                                                        !o.options.fsrs_reschedule;
                                                    cx.notify();
                                                }
                                            })),
                                        )
                                    }),
                            )
                            .when(fsrs, |el| {
                                el.child(label("Desired Retention (0.70–0.99)", colors))
                                    .child(opts.desired_retention.clone())
                                    .child(label("FSRS Parameters", colors))
                                    .child(opts.fsrs_params.clone())
                                    .child(
                                        control(
                                            "opts-opt-fsrs",
                                            "Optimize FSRS Parameters",
                                            colors,
                                            false,
                                        )
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            let target = par_out.clone();
                                            this.read(
                                                window,
                                                cx,
                                                move |study| study.optimize_fsrs(deck_id),
                                                move |this, res, _, cx| match res {
                                                    Ok(weights) => {
                                                        let s = weights
                                                            .iter()
                                                            .map(|w| format!("{w:.4}"))
                                                            .collect::<Vec<_>>()
                                                            .join(", ");
                                                        target.update(cx, |f, cx| f.set_value(s, cx));
                                                    }
                                                    Err(e) => this.error = Some(e.to_string()),
                                                },
                                            );
                                        })),
                                    )
                            })
                            .child(label("Bury Siblings", colors))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(4.))
                                    .child(
                                        control("opts-bury-new", "New", colors, base.bury_new)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(o) =
                                                    this.desktop.deck_options.as_mut()
                                                {
                                                    o.options.bury_new = !o.options.bury_new;
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        control("opts-bury-rev", "Reviews", colors, base.bury_reviews)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(o) =
                                                    this.desktop.deck_options.as_mut()
                                                {
                                                    o.options.bury_reviews =
                                                        !o.options.bury_reviews;
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        control(
                                            "opts-bury-int",
                                            "Interday Learning",
                                            colors,
                                            base.bury_interday,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(o) = this.desktop.deck_options.as_mut() {
                                                o.options.bury_interday = !o.options.bury_interday;
                                                cx.notify();
                                            }
                                        })),
                                    ),
                            )
                            .child(label("New Card Gather / Sort & Review Sort Order", colors))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(4.))
                                    .child(
                                        control(
                                            "opts-gather",
                                            format!("Gather: {}", base.new_gather_order),
                                            colors,
                                            false,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(o) = this.desktop.deck_options.as_mut() {
                                                o.options.new_gather_order =
                                                    (o.options.new_gather_order + 1) % 5;
                                                cx.notify();
                                            }
                                        })),
                                    )
                                    .child(
                                        control(
                                            "opts-nsort",
                                            format!("New Sort: {}", base.new_sort_order),
                                            colors,
                                            false,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(o) = this.desktop.deck_options.as_mut() {
                                                o.options.new_sort_order =
                                                    (o.options.new_sort_order + 1) % 4;
                                                cx.notify();
                                            }
                                        })),
                                    )
                                    .child(
                                        control(
                                            "opts-rsort",
                                            format!("Review Sort: {}", base.review_sort_order),
                                            colors,
                                            false,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(o) = this.desktop.deck_options.as_mut() {
                                                o.options.review_sort_order =
                                                    (o.options.review_sort_order + 1) % 7;
                                                cx.notify();
                                            }
                                        })),
                                    ),
                            )
                        })
                        .when(tab == 2, |el| {
                            el.child(label("Max Interval (days) & Starting Ease", colors))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .child(div().flex_1().child(opts.max_interval.clone()))
                                        .child(div().flex_1().child(opts.starting_ease.clone())),
                                )
                                .child(label("Leech Threshold & Action", colors))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .items_center()
                                        .child(div().flex_1().child(opts.leech_threshold.clone()))
                                        .child(
                                            control(
                                                "opts-leech-act",
                                                if base.leech_action == 0 {
                                                    "Suspend Card"
                                                } else {
                                                    "Tag Only"
                                                },
                                                colors,
                                                false,
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(o) =
                                                    this.desktop.deck_options.as_mut()
                                                {
                                                    o.options.leech_action =
                                                        if o.options.leech_action == 0 { 1 } else { 0 };
                                                    cx.notify();
                                                }
                                            })),
                                        ),
                                )
                                .child(label("Timer Limit (seconds) & Show Timer", colors))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .items_center()
                                        .child(div().flex_1().child(opts.timer_limit.clone()))
                                        .child(
                                            control(
                                                "opts-show-timer",
                                                if base.show_timer {
                                                    "✓ Show Answer Timer"
                                                } else {
                                                    "Show Answer Timer"
                                                },
                                                colors,
                                                base.show_timer,
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(o) =
                                                    this.desktop.deck_options.as_mut()
                                                {
                                                    o.options.show_timer = !o.options.show_timer;
                                                    cx.notify();
                                                }
                                            })),
                                        ),
                                )
                        })
                        .when_some(val_err, |el, msg| {
                            el.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.red())
                                    .child(msg),
                            )
                        })
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("opts-save", "Save Options", colors, true).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.submit_deck_options(window, cx);
                                    }),
                                ),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(cs) = &self.desktop.custom_study_modal {
            let preset_idx = cs.preset_idx;
            let cram_kind = cs.cram_kind;
            return Some(
                modal_backdrop(
                    &format!("Custom Study — {}", cs.deck_name),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(label("Preset", colors))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .children(
                                    [
                                        (0, "Increase today's new card limit"),
                                        (1, "Increase today's review card limit"),
                                        (2, "Review forgotten cards (days)"),
                                        (3, "Review ahead (days)"),
                                        (4, "Preview new cards (days)"),
                                        (5, "Study by card state or tag"),
                                    ]
                                    .map(|(idx, lbl)| {
                                        grouped_control(
                                            ("cs-preset", idx),
                                            lbl,
                                            colors,
                                            preset_idx == idx,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(c) =
                                                this.desktop.custom_study_modal.as_mut()
                                            {
                                                c.preset_idx = idx;
                                                cx.notify();
                                            }
                                        }))
                                    }),
                                ),
                        )
                        .child(label(
                            match preset_idx {
                                0 | 1 => "Cards to add",
                                2 | 3 | 4 => "Days",
                                _ => "Card limit",
                            },
                            colors,
                        ))
                        .child(cs.amount.clone())
                        .when(preset_idx == 5, |el| {
                            el.child(label("Card State", colors))
                                .child(
                                    div().flex().gap(px(4.)).children(
                                        [
                                            (CustomStudyCramKind::Due, "Due"),
                                            (CustomStudyCramKind::New, "New"),
                                            (CustomStudyCramKind::Review, "Review"),
                                            (CustomStudyCramKind::All, "All"),
                                        ]
                                        .map(|(kind, lbl)| {
                                            control(
                                                ("cs-kind", kind as usize),
                                                lbl,
                                                colors,
                                                cram_kind == kind,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(c) =
                                                    this.desktop.custom_study_modal.as_mut()
                                                {
                                                    c.cram_kind = kind;
                                                    cx.notify();
                                                }
                                            }))
                                        }),
                                    ),
                                )
                                .child(label("Include Tags (optional)", colors))
                                .child(cs.tags.clone())
                        })
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("cs-go", "Study", colors, true).on_click(cx.listener(
                                    |this, _, window, cx| this.submit_custom_study(window, cx),
                                )),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(bt) = &self.desktop.bulk_tags_modal {
            return Some(
                modal_backdrop(
                    if bt.is_remove { "Remove Tags" } else { "Add Tags" },
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(label("Tags (space-separated)", colors))
                        .child(bt.tags.clone())
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("bt-save", "Apply", colors, true).on_click(cx.listener(
                                    |this, _, window, cx| this.submit_bulk_tags(window, cx),
                                )),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(rp) = &self.desktop.reposition_modal {
            let val_err = rp.validation_error.clone();
            return Some(
                modal_backdrop(
                    "Reposition New Cards",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(label("Start Position & Step", colors))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(div().flex_1().child(rp.start.clone()))
                                .child(div().flex_1().child(rp.step.clone())),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .child(
                                    control("rp-rand", "Randomize", colors, rp.randomize).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            if let Some(r) =
                                                this.desktop.reposition_modal.as_mut()
                                            {
                                                r.randomize = !r.randomize;
                                                cx.notify();
                                            }
                                        }),
                                    ),
                                )
                                .child(
                                    control("rp-shift", "Shift existing", colors, rp.shift).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            if let Some(r) =
                                                this.desktop.reposition_modal.as_mut()
                                            {
                                                r.shift = !r.shift;
                                                cx.notify();
                                            }
                                        }),
                                    ),
                                ),
                        )
                        .when_some(val_err, |el, msg| {
                            el.child(div().text_size(px(12.)).text_color(colors.red()).child(msg))
                        })
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("rp-save", "Reposition", colors, true).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.submit_reposition(window, cx)
                                    }),
                                ),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(fr) = &self.desktop.find_replace_modal {
            return Some(
                modal_backdrop(
                    "Find & Replace",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(label("Find", colors))
                        .child(fr.search.clone())
                        .child(label("Replace With", colors))
                        .child(fr.replace.clone())
                        .child(label("In Field (leave blank for all fields)", colors))
                        .child(fr.field.clone())
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("fr-save", "Replace", colors, true).on_click(cx.listener(
                                    |this, _, window, cx| this.submit_find_replace(window, cx),
                                )),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some(cn) = &self.desktop.change_notetype_modal {
            let note_ids = cn.note_ids.clone();
            let selected_id = cn.selected_id;
            return Some(
                modal_backdrop(
                    "Change Note Type",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(label("Select Target Note Type", colors))
                        .children(self.desktop.models.iter().map(|m| {
                            let mid = m.id;
                            grouped_control(
                                ("cn-nt", mid as usize),
                                m.name.clone(),
                                colors,
                                selected_id == Some(mid),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(c) = this.desktop.change_notetype_modal.as_mut() {
                                    c.selected_id = Some(mid);
                                    cx.notify();
                                }
                            }))
                        }))
                        .child(
                            div().flex().justify_end().gap(px(6.)).child(
                                control("cn-save", "Change", colors, true).on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if let Some(target_id) = selected_id {
                                            this.desktop.change_notetype_modal = None;
                                            this.update_surface(window, cx);
                                            this.submit(
                                                Request::ChangeNotetypeBulk(
                                                    note_ids.clone(),
                                                    target_id,
                                                ),
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                )),
                            ),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some((front, back)) = &self.desktop.browse_preview {
            return Some(
                modal_backdrop(
                    "Card Preview",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(label("Front", colors))
                        .child(
                            div()
                                .p(px(12.))
                                .rounded(px(10.))
                                .bg(colors.surface_glass())
                                .border_1()
                                .border_color(colors.hairline())
                                .child(front.clone()),
                        )
                        .child(label("Back", colors))
                        .child(
                            div()
                                .p(px(12.))
                                .rounded(px(10.))
                                .bg(colors.surface_glass())
                                .border_1()
                                .border_color(colors.hairline())
                                .child(back.clone()),
                        ),
                    colors,
                    cx.listener(|this, _, window, cx| {
                        this.desktop.close_active_modal();
                        this.update_surface(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        if let Some((deck_id, deck_name, _)) = &self.desktop.deck_menu {
            let deck_id = *deck_id;
            let deck_name = deck_name.clone();
            let confirming = self.desktop.confirm_delete_deck == Some(deck_id);
            return Some(
                div()
                    .id("deck-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.desktop.deck_menu = None;
                        this.desktop.confirm_delete_deck = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id("deck-menu-popover")
                            .absolute()
                            .top(px(64.))
                            .right(px(40.))
                            .w(px(230.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .shadow(card_shadow(colors))
                            .rounded(px(14.))
                            .p(px(10.))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(4.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(deck_name.clone()),
                            )
                            .child(grouped_control("dm-rename", "Rename Deck", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.desktop.deck_menu = None;
                                    this.deck_form(Some(deck_id), deck_name.clone(), window, cx);
                                }),
                            ))
                            .child(grouped_control("dm-opts", "Deck Options", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.desktop.deck_menu = None;
                                    this.open_deck_options(deck_id, window, cx);
                                }),
                            ))
                            .child(grouped_control("dm-desc", "Description", colors, false).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.desktop.deck_menu = None;
                                    this.open_deck_description(deck_id, window, cx);
                                }),
                            ))
                            .child(
                                grouped_control("dm-rebuild", "Rebuild (if Filtered)", colors, false)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.desktop.deck_menu = None;
                                        this.submit(Request::RebuildFilteredDeck(deck_id), window, cx);
                                    })),
                            )
                            .child(
                                grouped_control("dm-empty", "Empty (if Filtered)", colors, false).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.desktop.deck_menu = None;
                                        this.submit(Request::EmptyFilteredDeck(deck_id), window, cx);
                                    }),
                                ),
                            )
                            .child(if confirming {
                                grouped_control("dm-del-confirm", "Confirm Delete Deck", colors, true)
                                    .text_color(colors.red())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.desktop.deck_menu = None;
                                        this.desktop.confirm_delete_deck = None;
                                        this.submit(Request::DeleteDeck(deck_id), window, cx);
                                    }))
                            } else {
                                grouped_control("dm-del", "Delete Deck", colors, false)
                                    .text_color(colors.red())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.desktop.confirm_delete_deck = Some(deck_id);
                                        cx.notify();
                                    }))
                            })
                            .with_animation(
                                "deck-menu-pop",
                                Animation::new(motion::FAST)
                                    .with_easing(motion::apple_ease_out),
                                |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 6.0)),
                            ),
                    )
                    .into_any_element(),
            );
        }
        if let Some((title, started)) = &self.desktop.closing_modal {
            let t = (started.elapsed().as_secs_f32() / motion::MICRO.as_secs_f32()).clamp(0.0, 1.0);
            let eased = motion::apple_ease_out(t);
            let alpha = 1.0 - eased;
            return Some(
                div()
                    .id("modal-closing-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(colors.scrim().opacity(alpha))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(500.0 - 14.0 * eased))
                            .p(px(20.))
                            .rounded(px(16.))
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .opacity(alpha)
                            .mt(px(eased * 10.0))
                            .child(heading(title.clone())),
                    )
                    .into_any_element(),
            );
        }
        None
    }
}

fn bar_chart(
    id: impl Into<gpui::ElementId>,
    values: Vec<u32>,
    max_val: u32,
    bar_color: impl Into<gpui::Hsla>,
    colors: Palette,
) -> Div {
    let bar_color: gpui::Hsla = bar_color.into();
    if values.iter().all(|&v| v == 0) {
        return div()
            .h(px(72.))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .bg(colors.pill_bg())
            .border_1()
            .border_color(colors.hairline())
            .text_size(px(12.))
            .text_color(rgb(colors.subdued))
            .child("No review data yet");
    }
    let sampled: Vec<u32> = if values.len() > 120 {
        let step = values.len().div_ceil(120);
        values
            .chunks(step)
            .map(|chunk| {
                let sum: u32 = chunk.iter().copied().sum();
                (sum / chunk.len().max(1) as u32).max(*chunk.iter().max().unwrap_or(&0) / 2)
            })
            .collect()
    } else {
        values
    };
    let max_val = sampled.iter().copied().max().unwrap_or(max_val).max(1);
    div()
        .h(px(100.))
        .w_full()
        .flex()
        .gap(px(2.))
        .items_end()
        .border_b_1()
        .border_color(rgb(colors.border))
        .child(
            div()
                .size_full()
                .flex()
                .gap(px(2.))
                .items_end()
                .children(sampled.into_iter().map(|count| {
                    div()
                        .flex_1()
                        .h(gpui::relative(count as f32 / max_val as f32))
                        .bg(bar_color)
                }))
                .with_animation(
                    id,
                    Animation::new(motion::EMPHASIS).with_easing(motion::apple_ease_out),
                    |el, delta| el.h(gpui::relative(delta)).opacity(0.35 + 0.65 * delta),
                ),
        )
}

fn modal_backdrop(
    title: &str,
    content: impl IntoElement,
    colors: Palette,
    on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id("modal-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(colors.scrim())
                .with_animation(
                    "modal-scrim-enter",
                    Animation::new(motion::FAST).with_easing(motion::apple_ease_out),
                    |el, delta| el.opacity(delta),
                ),
        )
        .child(
            div()
                .id("modal-card")
                .relative()
                .w(px(500.))
                .max_h(px(520.))
                .overflow_hidden()
                .bg(colors.elevated_bg())
                .border_1()
                .border_color(colors.hairline())
                .shadow(card_shadow(colors))
                .rounded(px(16.))
                .flex()
                .flex_col()
                .child(inner_highlight_strip(colors))
                .child(
                    div()
                        .id("modal-card-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(heading(title.to_owned()))
                                .child(
                                    control("modal-close", "✕", colors, false)
                                        .w(px(28.))
                                        .px(px(0.))
                                        .on_click(on_close),
                                ),
                        )
                        .child(content),
                )
                .with_animation(
                    "modal-card-enter",
                    Animation::new(motion::NORMAL).with_easing(motion::apple_ease_out),
                    |el, delta| {
                        el.opacity(delta)
                            .w(px(484.0 + 16.0 * delta))
                            .mt(px((1.0 - delta) * 10.0))
                    },
                ),
        )
}

fn render_cached_face(face: &CachedNativeFace, colors: Palette) -> AnyElement {
    let text = (!face.text.is_empty()).then(|| {
        if face.highlights.is_empty() {
            div()
                .max_w(px(750.))
                .child(face.text.clone())
                .into_any_element()
        } else {
            div()
                .max_w(px(750.))
                .child(
                    StyledText::new(face.text.clone())
                        .with_highlights(face.highlights.iter().cloned()),
                )
                .into_any_element()
        }
    });
    let image = face.image.as_ref().map(|path| {
        img(path.clone())
            .object_fit(gpui::ObjectFit::Contain)
            .w_full()
            .max_w(px(680.))
            .max_h(px(320.))
            .into_any_element()
    });
    let _ = colors;
    match (text, image) {
        (Some(text), Some(image)) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .child(text)
            .child(image)
            .into_any_element(),
        (Some(text), None) => text,
        (None, Some(image)) => image,
        (None, None) => div().into_any_element(),
    }
}

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
fn label(text: impl Into<SharedString>, colors: Palette) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(colors.subdued))
        .child(text.into())
}
fn centered(title: &'static str, detail: impl Into<SharedString>, colors: Palette) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(heading(title))
        .child(label(detail, colors))
}
fn column(name: &'static str) -> Div {
    div()
        .w(px(72.))
        .text_right()
        .pr(px(10.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .child(name)
}
fn count_cell(count: usize, color: u32) -> Div {
    div()
        .w(px(72.))
        .text_right()
        .pr(px(10.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(color))
        .child(count.to_string())
}
fn inner_highlight_strip(colors: Palette) -> Div {
    div()
        .absolute()
        .top_0()
        .left(px(8.))
        .right(px(8.))
        .h(px(1.))
        .bg(colors.inner_highlight())
}
pub(super) fn toast_shadow(colors: Palette) -> Vec<gpui::BoxShadow> {
    card_shadow(colors)
}
fn card_shadow(colors: Palette) -> Vec<gpui::BoxShadow> {
    let (ambient, contact, blur, offset_y) = if colors.dark {
        (gpui::rgba(0x0000004d), gpui::rgba(0x00000033), 18., 5.)
    } else {
        (gpui::rgba(0x0000000f), gpui::rgba(0x0000000a), 12., 3.)
    };
    vec![
        gpui::BoxShadow {
            color: ambient.into(),
            offset: gpui::point(px(0.), px(offset_y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        },
        gpui::BoxShadow {
            color: contact.into(),
            offset: gpui::point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
        },
    ]
}
fn glass_card(colors: Palette) -> Div {
    div()
        .relative()
        .overflow_hidden()
        .rounded(px(16.))
        .bg(colors.card_bg())
        .border_1()
        .border_color(colors.hairline())
        .shadow(card_shadow(colors))
        .child(inner_highlight_strip(colors))
}
fn compact_control(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    colors: Palette,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .relative()
        .overflow_hidden()
        .h(px(26.))
        .px(px(10.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(colors.hairline())
        .bg(colors.pill_bg())
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(colors.subdued))
        .cursor_pointer()
        .hover(|style| style.bg(colors.pill_hover()).text_color(rgb(colors.text)))
        .child(name.into())
}
fn control(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    colors: Palette,
    active: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .relative()
        .overflow_hidden()
        .h(px(28.))
        .px(px(12.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .border_1()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .border_color(if active {
            colors.accent_tint()
        } else {
            colors.hairline()
        })
        .bg(if active {
            colors.accent_tint()
        } else {
            colors.pill_bg()
        })
        .text_color(rgb(if active { colors.accent } else { colors.text }))
        .hover(|style| style.bg(colors.pill_hover()))
        .child(inner_highlight_strip(colors))
        .child(name.into())
}
fn primary_control(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    colors: Palette,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .relative()
        .overflow_hidden()
        .h(px(30.))
        .px(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded_full()
        .border_1()
        .border_color(colors.inner_highlight())
        .bg(rgb(colors.accent))
        .text_color(rgb(colors.on_accent))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|style| style.opacity(0.9))
        .child(inner_highlight_strip(colors))
        .child(name.into())
}
fn grouped_control(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    colors: Palette,
    active: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .px(px(10.))
        .flex_none()
        .flex()
        .items_center()
        .justify_start()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .bg(if active {
            colors.accent_tint()
        } else {
            gpui::transparent_black()
        })
        .text_color(rgb(if active { colors.accent } else { colors.text }))
        .hover(|style| style.bg(colors.pill_hover()))
        .child(name.into())
}
fn shortcut_badge(key: &'static str, colors: Palette, inverted: bool) -> Div {
    div()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(4.))
        .text_size(px(10.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if inverted {
            rgb(colors.on_accent)
        } else {
            rgb(colors.subdued)
        })
        .bg(if inverted {
            gpui::rgba(0xffffff33).into()
        } else {
            colors.pill_bg()
        })
        .border_1()
        .border_color(if inverted {
            gpui::rgba(0xffffff44).into()
        } else {
            colors.hairline()
        })
        .child(key)
}
fn anki_text(html: &str) -> String {
    anki::text::strip_html(html)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
