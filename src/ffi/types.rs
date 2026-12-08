use serde::{Deserialize, Serialize};

use crate::presentation::{Align, CardPayload, NativeCard, NativeFace, NativeStyle, Presentation, Span, TtsSpec, WebCard};
use crate::study::{
    BrowseCardState, BrowseMode, BrowsePage, BrowseRow, CardInfo, CardRevlogEntry, Counts,
    CustomStudyCramKind, CustomStudyPreset, Deck, DeckOptions, DeckPreset, FilteredDeckConfig,
    NoteDraft, NoteTypeChoice, Rating, ReviewCard, SortMode, StatsSummary, StudyView,
};
use crate::theme::{Palette, Theme};

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum FfiRequest {
    Open {
        path: String,
        #[serde(default)]
        create: bool,
        #[serde(default)]
        demo: bool,
    },
    OpenWithMediaPaths {
        path: String,
        media_folder: String,
        media_db: String,
        #[serde(default)]
        create: bool,
    },
    RestorePackage {
        package_path: String,
        parent_dir: String,
    },
    Refresh,
    SelectDeck {
        id: i64,
    },
    Grade {
        ticket: u64,
        rating: FfiRating,
        milliseconds: u32,
    },
    CompareAnswer {
        ticket: u64,
        input: String,
    },
    Undo,
    Redo,
    ImportApkg {
        path: String,
    },
    ExportApkg {
        path: String,
        #[serde(default)]
        query: String,
        #[serde(default)]
        include_scheduling: bool,
        #[serde(default)]
        include_media: bool,
        #[serde(default)]
        include_deck_configs: bool,
    },
    ExportColpkg {
        path: String,
        #[serde(default)]
        with_media: bool,
        #[serde(default)]
        legacy: bool,
    },
    ExportSelectedApkg {
        path: String,
        card_ids: Vec<i64>,
        #[serde(default)]
        include_scheduling: bool,
        #[serde(default)]
        include_media: bool,
        #[serde(default)]
        include_deck_configs: bool,
    },
    Sync {
        credentials: Option<FfiSyncCredentials>,
        #[serde(default = "default_true")]
        include_media: bool,
    },
    FullUpload {
        #[serde(default = "default_true")]
        include_media: bool,
    },
    FullDownload {
        #[serde(default = "default_true")]
        include_media: bool,
    },
    IsSignedIn,
    LogoutSync,
    Browse {
        query: String,
        mode: FfiBrowseMode,
        #[serde(default)]
        sort: FfiSortColumn,
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        offset: usize,
    },
    CardInfo {
        card_id: i64,
    },
    NoteTypes,
    NoteDraft {
        id: i64,
    },
    CreateNote {
        notetype_id: i64,
        deck_id: i64,
        fields: Vec<String>,
        #[serde(default)]
        tags: String,
    },
    EditNote {
        note_id: i64,
        notetype_id: i64,
        fields: Vec<String>,
        #[serde(default)]
        tags: String,
    },
    CreateDeck {
        name: String,
    },
    RenameDeck {
        id: i64,
        name: String,
    },
    DeleteDeck {
        id: i64,
    },
    GetDeckDescription {
        id: i64,
    },
    SetDeckDescription {
        id: i64,
        description: String,
    },
    GetDeckConfig {
        deck_id: i64,
    },
    UpdateDeckConfig {
        deck_id: i64,
        options: FfiDeckOptions,
    },
    OptimizeFsrs {
        deck_id: i64,
    },
    ListPresets,
    CreatePreset {
        name: String,
        clone_from_id: Option<i64>,
    },
    RenamePreset {
        preset_id: i64,
        name: String,
    },
    DeletePreset {
        preset_id: i64,
    },
    AssignPreset {
        deck_id: i64,
        preset_id: i64,
    },
    CreateFilteredDeck {
        config: FfiFilteredDeckConfig,
    },
    UpdateFilteredDeck {
        deck_id: i64,
        config: FfiFilteredDeckConfig,
    },
    RebuildFilteredDeck {
        deck_id: i64,
    },
    EmptyFilteredDeck {
        deck_id: i64,
    },
    CustomStudy {
        deck_id: i64,
        preset: FfiCustomStudyPreset,
    },
    BuryCards {
        card_ids: Vec<i64>,
    },
    BuryNotes {
        note_ids: Vec<i64>,
    },
    SuspendCards {
        card_ids: Vec<i64>,
    },
    SuspendNotes {
        note_ids: Vec<i64>,
    },
    UnsuspendCards {
        card_ids: Vec<i64>,
    },
    SetUserFlag {
        card_ids: Vec<i64>,
        flag: u32,
    },
    ToggleMark {
        note_ids: Vec<i64>,
    },
    RemoveNotes {
        note_ids: Vec<i64>,
    },
    SetDeck {
        card_ids: Vec<i64>,
        deck_id: i64,
    },
    ForgetCards {
        card_ids: Vec<i64>,
        #[serde(default)]
        restore_original_position: bool,
        #[serde(default)]
        reset_counts: bool,
    },
    SetDueDate {
        card_ids: Vec<i64>,
        days: String,
    },
    AddTags {
        note_ids: Vec<i64>,
        tags: String,
    },
    RemoveTags {
        note_ids: Vec<i64>,
        tags: String,
    },
    RepositionCards {
        card_ids: Vec<i64>,
        start: u32,
        step: u32,
        #[serde(default)]
        randomize: bool,
        #[serde(default)]
        shift_existing: bool,
    },
    FindAndReplace {
        note_ids: Vec<i64>,
        search: String,
        replace: String,
        field: Option<String>,
    },
    ChangeNotetypeBulk {
        note_ids: Vec<i64>,
        new_notetype_id: i64,
    },
    AllTags,
    StatsSummary {
        #[serde(default)]
        query: String,
        #[serde(default = "default_stats_days")]
        days: u32,
    },
    StudiedToday,
    CheckDatabase,
    CreateBackup {
        backup_folder: String,
        #[serde(default)]
        force: bool,
    },
    AddMediaFile {
        path: String,
    },
    UnusedMedia,
    TrashMedia {
        files: Vec<String>,
    },
    WebPayload {
        #[serde(default)]
        answer: bool,
        comparison: Option<String>,
        #[serde(default)]
        dark: bool,
    },
    ThemeLoad {
        folder: String,
    },
    ThemeApply {
        theme: Theme,
        folder: String,
    },
}

fn default_true() -> bool {
    true
}

fn default_stats_days() -> u32 {
    30
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiRating {
    Again,
    Hard,
    Good,
    Easy,
}

impl From<FfiRating> for Rating {
    fn from(r: FfiRating) -> Self {
        match r {
            FfiRating::Again => Rating::Again,
            FfiRating::Hard => Rating::Hard,
            FfiRating::Good => Rating::Good,
            FfiRating::Easy => Rating::Easy,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct FfiSyncCredentials {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiBrowseMode {
    Cards,
    Notes,
}

impl From<FfiBrowseMode> for BrowseMode {
    fn from(m: FfiBrowseMode) -> Self {
        match m {
            FfiBrowseMode::Cards => BrowseMode::Cards,
            FfiBrowseMode::Notes => BrowseMode::Notes,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiSortColumn {
    #[default]
    None,
    SortField,
    Deck,
    Tags,
    Interval,
}

impl FfiSortColumn {
    pub fn to_sort_mode(self, reverse: bool) -> SortMode {
        use anki::browser_table::Column;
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

#[derive(Debug, Clone, Serialize)]
pub struct FfiCounts {
    pub new: usize,
    pub learning: usize,
    pub review: usize,
}

impl From<Counts> for FfiCounts {
    fn from(c: Counts) -> Self {
        Self {
            new: c.new,
            learning: c.learning,
            review: c.review,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiDeck {
    pub id: i64,
    pub name: String,
    pub depth: u32,
    pub total_cards: u32,
    pub counts: FfiCounts,
}

impl From<&Deck> for FfiDeck {
    fn from(d: &Deck) -> Self {
        Self {
            id: d.id,
            name: d.name.clone(),
            depth: d.depth,
            total_cards: d.total_cards,
            counts: d.counts.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiSpan {
    pub start: usize,
    pub end: usize,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub cloze: bool,
    pub code: bool,
    pub sub: bool,
    pub sup: bool,
    pub heading: bool,
    pub quote: bool,
}

impl From<&Span> for FfiSpan {
    fn from(s: &Span) -> Self {
        Self {
            start: s.range.start,
            end: s.range.end,
            bold: s.attrs.bold(),
            italic: s.attrs.italic(),
            underline: s.attrs.underline(),
            strike: s.attrs.strike(),
            cloze: s.attrs.cloze(),
            code: s.attrs.code(),
            sub: s.attrs.sub(),
            sup: s.attrs.sup(),
            heading: s.attrs.heading(),
            quote: s.attrs.quote(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiNativeFace {
    pub text: String,
    pub spans: Vec<FfiSpan>,
    pub image: Option<String>,
    pub sounds: Vec<String>,
}

impl From<&NativeFace> for FfiNativeFace {
    fn from(f: &NativeFace) -> Self {
        Self {
            text: f.text.clone(),
            spans: f.spans.iter().map(FfiSpan::from).collect(),
            image: f.image.clone(),
            sounds: f.sounds.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiAlign {
    Left,
    Center,
    Right,
}

impl From<Align> for FfiAlign {
    fn from(a: Align) -> Self {
        match a {
            Align::Left => Self::Left,
            Align::Center => Self::Center,
            Align::Right => Self::Right,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiNativeStyle {
    pub size: f32,
    pub line_height: f32,
    pub align: FfiAlign,
    pub font: String,
    pub text_color: Option<u32>,
    pub background: Option<u32>,
    pub margin: Option<f32>,
    pub padding: Option<f32>,
    pub cloze_color: Option<u32>,
    pub night_cloze_color: Option<u32>,
}

impl From<NativeStyle> for FfiNativeStyle {
    fn from(s: NativeStyle) -> Self {
        Self {
            size: s.size,
            line_height: s.line_height,
            align: s.align.into(),
            font: s.font.to_string(),
            text_color: s.text_color,
            background: s.background,
            margin: s.margin,
            padding: s.padding,
            cloze_color: s.cloze_color,
            night_cloze_color: s.night_cloze_color,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiNativeCard {
    pub front: FfiNativeFace,
    pub back: FfiNativeFace,
    pub repeats_front: bool,
    pub style: FfiNativeStyle,
}

impl From<&NativeCard> for FfiNativeCard {
    fn from(c: &NativeCard) -> Self {
        Self {
            front: FfiNativeFace::from(&c.front),
            back: FfiNativeFace::from(&c.back),
            repeats_front: c.repeats_front,
            style: c.style.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiTtsSpec {
    pub field_text: String,
    pub lang: String,
    pub speed: f32,
}

impl From<&TtsSpec> for FfiTtsSpec {
    fn from(t: &TtsSpec) -> Self {
        Self {
            field_text: t.field_text.clone(),
            lang: t.lang.clone(),
            speed: t.speed,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiWebCard {
    pub front: String,
    pub back: String,
    pub css: String,
    pub template_number: u32,
    pub has_typing: bool,
    pub front_sounds: Vec<String>,
    pub back_sounds: Vec<String>,
    pub front_tts: Vec<FfiTtsSpec>,
    pub back_tts: Vec<FfiTtsSpec>,
    pub has_hints: bool,
}

impl From<&WebCard> for FfiWebCard {
    fn from(w: &WebCard) -> Self {
        Self {
            front: w.front.clone(),
            back: w.back.clone(),
            css: w.css.clone(),
            template_number: w.template_number,
            has_typing: w.has_typing,
            front_sounds: w.front_sounds.clone(),
            back_sounds: w.back_sounds.clone(),
            front_tts: w.front_tts.iter().map(FfiTtsSpec::from).collect(),
            back_tts: w.back_tts.iter().map(FfiTtsSpec::from).collect(),
            has_hints: w.has_hints,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FfiPresentation {
    Native(FfiNativeCard),
    Web(FfiWebCard),
}

impl From<&Presentation> for FfiPresentation {
    fn from(p: &Presentation) -> Self {
        match p {
            Presentation::Native(n) => Self::Native(FfiNativeCard::from(n)),
            Presentation::Web(w) => Self::Web(FfiWebCard::from(w)),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiCardPayload {
    pub html: String,
    pub css: String,
    pub side: String,
    pub template_number: u32,
    pub dark: bool,
    pub needs_mathjax: bool,
    pub needs_image_occlusion: bool,
}

impl From<CardPayload> for FfiCardPayload {
    fn from(p: CardPayload) -> Self {
        Self {
            html: p.html,
            css: p.css,
            side: p.side.to_string(),
            template_number: p.template_number,
            dark: p.dark,
            needs_mathjax: p.needs_mathjax,
            needs_image_occlusion: p.needs_image_occlusion,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiReviewCard {
    pub ticket: u64,
    pub card_id: i64,
    pub note_id: i64,
    pub flag: u8,
    pub marked: bool,
    pub deck: String,
    pub presentation: FfiPresentation,
    pub intervals: [String; 4],
}

impl From<&ReviewCard> for FfiReviewCard {
    fn from(c: &ReviewCard) -> Self {
        Self {
            ticket: c.ticket,
            card_id: c.card_id,
            note_id: c.note_id,
            flag: c.flag,
            marked: c.marked,
            deck: c.deck.clone(),
            presentation: FfiPresentation::from(&c.presentation),
            intervals: c.intervals.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiStudyView {
    pub deck: i64,
    pub name: String,
    pub decks: Vec<FfiDeck>,
    pub counts: FfiCounts,
    pub completed: usize,
    pub card: Option<FfiReviewCard>,
    pub card_error: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub media: String,
    pub message: Option<String>,
}

impl From<&StudyView> for FfiStudyView {
    fn from(v: &StudyView) -> Self {
        Self {
            deck: v.deck,
            name: v.name.clone(),
            decks: v.decks.iter().map(FfiDeck::from).collect(),
            counts: v.counts.into(),
            completed: v.completed,
            card: v.card.as_ref().map(FfiReviewCard::from),
            card_error: v.card_error.clone(),
            can_undo: v.can_undo,
            can_redo: v.can_redo,
            undo_label: v.undo_label.clone(),
            redo_label: v.redo_label.clone(),
            media: v.media.to_string_lossy().into_owned(),
            message: v.message.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiBrowseCardState {
    New,
    Learning,
    Review,
    Relearning,
}

impl From<BrowseCardState> for FfiBrowseCardState {
    fn from(s: BrowseCardState) -> Self {
        match s {
            BrowseCardState::New => Self::New,
            BrowseCardState::Learning => Self::Learning,
            BrowseCardState::Review => Self::Review,
            BrowseCardState::Relearning => Self::Relearning,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiBrowseRow {
    pub key: i64,
    pub note_id: i64,
    pub title: String,
    pub detail: String,
    pub deck_name: String,
    pub state: FfiBrowseCardState,
    pub due: i64,
    pub interval: i32,
    pub flag: u8,
    pub suspended: bool,
    pub buried: bool,
    pub tags: String,
}

impl From<BrowseRow> for FfiBrowseRow {
    fn from(r: BrowseRow) -> Self {
        Self {
            key: r.key,
            note_id: r.note_id,
            title: r.title,
            detail: r.detail,
            deck_name: r.deck_name,
            state: r.state.into(),
            due: r.due,
            interval: r.interval,
            flag: r.flag,
            suspended: r.suspended,
            buried: r.buried,
            tags: r.tags,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiBrowsePage {
    pub rows: Vec<FfiBrowseRow>,
    pub total: usize,
    pub offset: usize,
}

impl From<BrowsePage> for FfiBrowsePage {
    fn from(p: BrowsePage) -> Self {
        Self {
            rows: p.rows.into_iter().map(FfiBrowseRow::from).collect(),
            total: p.total,
            offset: p.offset,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiNoteTypeChoice {
    pub id: i64,
    pub name: String,
    pub fields: Vec<String>,
}

impl From<NoteTypeChoice> for FfiNoteTypeChoice {
    fn from(n: NoteTypeChoice) -> Self {
        Self {
            id: n.id,
            name: n.name,
            fields: n.fields,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiNoteDraft {
    pub id: i64,
    pub model: FfiNoteTypeChoice,
    pub fields: Vec<String>,
    pub tags: String,
}

impl From<NoteDraft> for FfiNoteDraft {
    fn from(d: NoteDraft) -> Self {
        Self {
            id: d.id,
            model: d.model.into(),
            fields: d.fields,
            tags: d.tags,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiCardRevlogEntry {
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

impl From<CardRevlogEntry> for FfiCardRevlogEntry {
    fn from(e: CardRevlogEntry) -> Self {
        Self {
            time: e.time,
            review_kind: e.review_kind,
            button_chosen: e.button_chosen,
            interval_secs: e.interval_secs,
            last_interval_secs: e.last_interval_secs,
            ease: e.ease,
            taken_secs: e.taken_secs,
            stability: e.stability,
            difficulty: e.difficulty,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiCardInfo {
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
    pub revlog: Vec<FfiCardRevlogEntry>,
}

impl From<CardInfo> for FfiCardInfo {
    fn from(c: CardInfo) -> Self {
        Self {
            card_id: c.card_id,
            note_id: c.note_id,
            deck: c.deck,
            original_deck: c.original_deck,
            added: c.added,
            first_review: c.first_review,
            latest_review: c.latest_review,
            due_date: c.due_date,
            due_position: c.due_position,
            interval: c.interval,
            ease: c.ease,
            reviews: c.reviews,
            lapses: c.lapses,
            average_secs: c.average_secs,
            total_secs: c.total_secs,
            card_type: c.card_type,
            notetype: c.notetype,
            stability: c.stability,
            difficulty: c.difficulty,
            fsrs_retrievability: c.fsrs_retrievability,
            fsrs_enabled: c.fsrs_enabled,
            desired_retention: c.desired_retention,
            fsrs_params: c.fsrs_params,
            preset: c.preset,
            revlog: c.revlog.into_iter().map(FfiCardRevlogEntry::from).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiDeckPreset {
    pub id: i64,
    pub name: String,
    pub use_count: u32,
}

impl From<DeckPreset> for FfiDeckPreset {
    fn from(p: DeckPreset) -> Self {
        Self {
            id: p.id,
            name: p.name,
            use_count: p.use_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfiDeckOptions {
    pub preset_id: i64,
    pub preset_name: String,
    pub new_per_day: u32,
    pub reviews_per_day: u32,
    pub learn_steps: Vec<f32>,
    pub relearn_steps: Vec<f32>,
    pub fsrs_enabled: bool,
    pub fsrs_reschedule: bool,
    pub desired_retention: f32,
    pub fsrs_params: Vec<f32>,
    pub bury_new: bool,
    pub bury_reviews: bool,
    pub bury_interday: bool,
    pub max_interval: u32,
    pub starting_ease: f32,
    pub leech_threshold: u32,
    pub leech_action: i32,
    pub new_gather_order: i32,
    pub new_sort_order: i32,
    pub review_sort_order: i32,
    pub timer_limit: u32,
    pub show_timer: bool,
}

impl From<DeckOptions> for FfiDeckOptions {
    fn from(o: DeckOptions) -> Self {
        Self {
            preset_id: o.preset_id,
            preset_name: o.preset_name,
            new_per_day: o.new_per_day,
            reviews_per_day: o.reviews_per_day,
            learn_steps: o.learn_steps,
            relearn_steps: o.relearn_steps,
            fsrs_enabled: o.fsrs_enabled,
            fsrs_reschedule: o.fsrs_reschedule,
            desired_retention: o.desired_retention,
            fsrs_params: o.fsrs_params,
            bury_new: o.bury_new,
            bury_reviews: o.bury_reviews,
            bury_interday: o.bury_interday,
            max_interval: o.max_interval,
            starting_ease: o.starting_ease,
            leech_threshold: o.leech_threshold,
            leech_action: o.leech_action,
            new_gather_order: o.new_gather_order,
            new_sort_order: o.new_sort_order,
            review_sort_order: o.review_sort_order,
            timer_limit: o.timer_limit,
            show_timer: o.show_timer,
        }
    }
}

impl From<FfiDeckOptions> for DeckOptions {
    fn from(o: FfiDeckOptions) -> Self {
        Self {
            preset_id: o.preset_id,
            preset_name: o.preset_name,
            new_per_day: o.new_per_day,
            reviews_per_day: o.reviews_per_day,
            learn_steps: o.learn_steps,
            relearn_steps: o.relearn_steps,
            fsrs_enabled: o.fsrs_enabled,
            fsrs_reschedule: o.fsrs_reschedule,
            desired_retention: o.desired_retention,
            fsrs_params: o.fsrs_params,
            bury_new: o.bury_new,
            bury_reviews: o.bury_reviews,
            bury_interday: o.bury_interday,
            max_interval: o.max_interval,
            starting_ease: o.starting_ease,
            leech_threshold: o.leech_threshold,
            leech_action: o.leech_action,
            new_gather_order: o.new_gather_order,
            new_sort_order: o.new_sort_order,
            review_sort_order: o.review_sort_order,
            timer_limit: o.timer_limit,
            show_timer: o.show_timer,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct FfiFilteredSecondSearch {
    pub search: String,
    pub limit: u32,
    pub order: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FfiFilteredDeckConfig {
    pub name: String,
    pub search: String,
    pub limit: u32,
    pub order: i32,
    pub reschedule: bool,
    pub second_search: Option<FfiFilteredSecondSearch>,
}

impl From<FfiFilteredDeckConfig> for FilteredDeckConfig {
    fn from(c: FfiFilteredDeckConfig) -> Self {
        Self {
            name: c.name,
            search: c.search,
            limit: c.limit,
            order: c.order,
            reschedule: c.reschedule,
            second_search: c.second_search.map(|s| (s.search, s.limit, s.order)),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiCustomStudyCramKind {
    Due,
    New,
    Review,
    All,
}

impl From<FfiCustomStudyCramKind> for CustomStudyCramKind {
    fn from(k: FfiCustomStudyCramKind) -> Self {
        match k {
            FfiCustomStudyCramKind::Due => CustomStudyCramKind::Due,
            FfiCustomStudyCramKind::New => CustomStudyCramKind::New,
            FfiCustomStudyCramKind::Review => CustomStudyCramKind::Review,
            FfiCustomStudyCramKind::All => CustomStudyCramKind::All,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FfiCustomStudyPreset {
    IncreaseNewLimit {
        delta: i32,
    },
    IncreaseReviewLimit {
        delta: i32,
    },
    ReviewForgotten {
        days: u32,
    },
    ReviewAhead {
        days: u32,
    },
    PreviewNew {
        days: u32,
    },
    StudyByTag {
        cram_kind: FfiCustomStudyCramKind,
        limit: u32,
        #[serde(default)]
        include_tags: Vec<String>,
        #[serde(default)]
        exclude_tags: Vec<String>,
    },
}

impl From<FfiCustomStudyPreset> for CustomStudyPreset {
    fn from(p: FfiCustomStudyPreset) -> Self {
        match p {
            FfiCustomStudyPreset::IncreaseNewLimit { delta } => {
                CustomStudyPreset::IncreaseNewLimit(delta)
            }
            FfiCustomStudyPreset::IncreaseReviewLimit { delta } => {
                CustomStudyPreset::IncreaseReviewLimit(delta)
            }
            FfiCustomStudyPreset::ReviewForgotten { days } => {
                CustomStudyPreset::ReviewForgotten { days }
            }
            FfiCustomStudyPreset::ReviewAhead { days } => {
                CustomStudyPreset::ReviewAhead { days }
            }
            FfiCustomStudyPreset::PreviewNew { days } => {
                CustomStudyPreset::PreviewNew { days }
            }
            FfiCustomStudyPreset::StudyByTag {
                cram_kind,
                limit,
                include_tags,
                exclude_tags,
            } => CustomStudyPreset::StudyByTag {
                kind: cram_kind.into(),
                limit,
                include_tags,
                exclude_tags,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiFilteredDeckCreated {
    pub deck_id: i64,
    pub view: FfiStudyView,
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiStatsSummary {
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
    pub calendar: Vec<(i32, u32)>,
    pub added_by_day: Vec<(i32, u32)>,
    pub time_by_day: Vec<(i32, u32)>,
    pub ease_counts: Vec<(u32, u32)>,
    pub intervals: Vec<(u32, u32)>,
    pub hourly_counts: Vec<(u32, u32)>,
    pub answer_buttons_learning: Vec<u32>,
    pub answer_buttons_young: Vec<u32>,
    pub answer_buttons_mature: Vec<u32>,
}

impl From<StatsSummary> for FfiStatsSummary {
    fn from(s: StatsSummary) -> Self {
        Self {
            days: s.days,
            studied_today_cards: s.studied_today_cards,
            studied_today_secs: s.studied_today_secs,
            card_counts_new: s.card_counts_new,
            card_counts_learning: s.card_counts_learning,
            card_counts_young: s.card_counts_young,
            card_counts_mature: s.card_counts_mature,
            card_counts_suspended: s.card_counts_suspended,
            card_counts_buried: s.card_counts_buried,
            true_retention_young_passed: s.true_retention_young_passed,
            true_retention_young_failed: s.true_retention_young_failed,
            true_retention_mature_passed: s.true_retention_mature_passed,
            true_retention_mature_failed: s.true_retention_mature_failed,
            average_ease: s.average_ease,
            average_retrievability: s.average_retrievability,
            reviews_by_day: s.reviews_by_day,
            calendar: s.calendar,
            added_by_day: s.added_by_day,
            time_by_day: s.time_by_day,
            ease_counts: s.ease_counts,
            intervals: s.intervals,
            hourly_counts: s.hourly_counts,
            answer_buttons_learning: s.answer_buttons_learning,
            answer_buttons_young: s.answer_buttons_young,
            answer_buttons_mature: s.answer_buttons_mature,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfiThemeState {
    pub theme: Theme,
    pub palette: Palette,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiEnvelope<T> {
    Ok(T),
    Err(String),
}
