import Foundation

// MARK: - FFI Envelope

enum FfiResponse<T: Decodable>: Decodable {
    case ok(T)
    case err(String)

    private enum CodingKeys: String, CodingKey {
        case ok
        case err
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if let errMsg = try container.decodeIfPresent(String.self, forKey: .err) {
            self = .err(errMsg)
        } else if container.contains(.ok) {
            let value = try container.decode(T.self, forKey: .ok)
            self = .ok(value)
        } else {
            throw DecodingError.dataCorrupted(
                DecodingError.Context(
                    codingPath: decoder.codingPath,
                    debugDescription: "Expected 'ok' or 'err' in FfiResponse"
                )
            )
        }
    }
}

struct EmptyResult: Decodable {
    init() {}
    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        _ = container.decodeNil()
    }
}

struct SyncCredentialsDTO: Encodable {
    let username: String
    let password: String
}

// MARK: - FFI Request

enum FfiRequest: Encodable {
    case open(path: String, create: Bool, demo: Bool)
    case openWithMediaPaths(path: String, mediaFolder: String, mediaDb: String, create: Bool)
    case restorePackage(packagePath: String, parentDir: String)
    case refresh
    case selectDeck(id: Int64)
    case grade(ticket: UInt64, rating: RatingDTO, milliseconds: UInt32)
    case compareAnswer(ticket: UInt64, input: String)
    case undo
    case redo

    case importApkg(path: String)
    case exportApkg(path: String, query: String, includeScheduling: Bool, includeMedia: Bool, includeDeckConfigs: Bool)
    case exportColpkg(path: String, withMedia: Bool, legacy: Bool)
    case exportSelectedApkg(path: String, cardIds: [Int64], includeScheduling: Bool, includeMedia: Bool, includeDeckConfigs: Bool)

    case sync(credentials: SyncCredentialsDTO?, includeMedia: Bool)
    case fullUpload(includeMedia: Bool)
    case fullDownload(includeMedia: Bool)
    case isSignedIn
    case logoutSync

    case browse(query: String, mode: BrowseModeDTO, sort: SortModeDTO, reverse: Bool, offset: Int)
    case cardInfo(cardId: Int64)
    case noteTypes
    case noteDraft(id: Int64)
    case createNote(notetypeId: Int64, deckId: Int64, fields: [String], tags: String)
    case editNote(noteId: Int64, notetypeId: Int64, fields: [String], tags: String)

    case createDeck(name: String)
    case renameDeck(id: Int64, name: String)
    case deleteDeck(id: Int64)
    case getDeckDescription(id: Int64)
    case setDeckDescription(id: Int64, description: String)

    case getDeckConfig(deckId: Int64)
    case updateDeckConfig(deckId: Int64, options: DeckOptionsDTO)
    case optimizeFsrs(deckId: Int64)
    case listPresets
    case createPreset(name: String, cloneFromId: Int64?)
    case renamePreset(presetId: Int64, name: String)
    case deletePreset(presetId: Int64)
    case assignPreset(deckId: Int64, presetId: Int64)

    case createFilteredDeck(config: FilteredDeckConfigDTO)
    case updateFilteredDeck(deckId: Int64, config: FilteredDeckConfigDTO)
    case rebuildFilteredDeck(deckId: Int64)
    case emptyFilteredDeck(deckId: Int64)
    case customStudy(deckId: Int64, preset: CustomStudyPresetDTO)

    case buryCards(cardIds: [Int64])
    case buryNotes(noteIds: [Int64])
    case suspendCards(cardIds: [Int64])
    case suspendNotes(noteIds: [Int64])
    case unsuspendCards(cardIds: [Int64])
    case setUserFlag(cardIds: [Int64], flag: UInt32)
    case toggleMark(noteIds: [Int64])
    case removeNotes(noteIds: [Int64])
    case setDeck(cardIds: [Int64], deckId: Int64)
    case forgetCards(cardIds: [Int64], restoreOriginalPosition: Bool, resetCounts: Bool)
    case setDueDate(cardIds: [Int64], days: String)

    case addTags(noteIds: [Int64], tags: String)
    case removeTags(noteIds: [Int64], tags: String)
    case repositionCards(cardIds: [Int64], start: UInt32, step: UInt32, randomize: Bool, shiftExisting: Bool)
    case findAndReplace(noteIds: [Int64], search: String, replace: String, field: String?)
    case changeNotetypeBulk(noteIds: [Int64], newNotetypeId: Int64)
    case allTags

    case statsSummary(query: String, days: UInt32)
    case studiedToday
    case checkDatabase
    case createBackup(backupFolder: String, force: Bool)
    case addMediaFile(path: String)
    case unusedMedia
    case trashMedia(files: [String])

    case webPayload(answer: Bool, comparison: String?, dark: Bool)
    case themeLoad(folder: String)
    case themeApply(theme: ThemeDTO, folder: String)

    private enum CodingKeys: String, CodingKey {
        case op
        case path, create, demo, media_folder, media_db, package_path, parent_dir
        case id, ticket, rating, milliseconds, input
        case query, include_scheduling, include_media, include_deck_configs, with_media, legacy, card_ids
        case credentials
        case mode, sort, reverse, offset
        case card_id, note_id, notetype_id, deck_id, fields, tags
        case name, description
        case options, preset_id, clone_from_id
        case config, preset
        case note_ids, flag, restore_original_position, reset_counts, days
        case start, step, randomize, shift_existing
        case search, replace, field, new_notetype_id
        case backup_folder, force, files
        case answer, comparison, dark
        case folder, theme
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .open(let path, let create, let demo):
            try c.encode("open", forKey: .op)
            try c.encode(path, forKey: .path)
            try c.encode(create, forKey: .create)
            try c.encode(demo, forKey: .demo)
        case .openWithMediaPaths(let path, let mediaFolder, let mediaDb, let create):
            try c.encode("open_with_media_paths", forKey: .op)
            try c.encode(path, forKey: .path)
            try c.encode(mediaFolder, forKey: .media_folder)
            try c.encode(mediaDb, forKey: .media_db)
            try c.encode(create, forKey: .create)
        case .restorePackage(let packagePath, let parentDir):
            try c.encode("restore_package", forKey: .op)
            try c.encode(packagePath, forKey: .package_path)
            try c.encode(parentDir, forKey: .parent_dir)
        case .refresh:
            try c.encode("refresh", forKey: .op)
        case .selectDeck(let id):
            try c.encode("select_deck", forKey: .op)
            try c.encode(id, forKey: .id)
        case .grade(let ticket, let rating, let milliseconds):
            try c.encode("grade", forKey: .op)
            try c.encode(ticket, forKey: .ticket)
            try c.encode(rating, forKey: .rating)
            try c.encode(milliseconds, forKey: .milliseconds)
        case .compareAnswer(let ticket, let input):
            try c.encode("compare_answer", forKey: .op)
            try c.encode(ticket, forKey: .ticket)
            try c.encode(input, forKey: .input)
        case .undo:
            try c.encode("undo", forKey: .op)
        case .redo:
            try c.encode("redo", forKey: .op)
        case .importApkg(let path):
            try c.encode("import_apkg", forKey: .op)
            try c.encode(path, forKey: .path)
        case .exportApkg(let path, let query, let includeScheduling, let includeMedia, let includeDeckConfigs):
            try c.encode("export_apkg", forKey: .op)
            try c.encode(path, forKey: .path)
            try c.encode(query, forKey: .query)
            try c.encode(includeScheduling, forKey: .include_scheduling)
            try c.encode(includeMedia, forKey: .include_media)
            try c.encode(includeDeckConfigs, forKey: .include_deck_configs)
        case .exportColpkg(let path, let withMedia, let legacy):
            try c.encode("export_colpkg", forKey: .op)
            try c.encode(path, forKey: .path)
            try c.encode(withMedia, forKey: .with_media)
            try c.encode(legacy, forKey: .legacy)
        case .exportSelectedApkg(let path, let cardIds, let includeScheduling, let includeMedia, let includeDeckConfigs):
            try c.encode("export_selected_apkg", forKey: .op)
            try c.encode(path, forKey: .path)
            try c.encode(cardIds, forKey: .card_ids)
            try c.encode(includeScheduling, forKey: .include_scheduling)
            try c.encode(includeMedia, forKey: .include_media)
            try c.encode(includeDeckConfigs, forKey: .include_deck_configs)
        case .sync(let credentials, let includeMedia):
            try c.encode("sync", forKey: .op)
            try c.encodeIfPresent(credentials, forKey: .credentials)
            try c.encode(includeMedia, forKey: .include_media)
        case .fullUpload(let includeMedia):
            try c.encode("full_upload", forKey: .op)
            try c.encode(includeMedia, forKey: .include_media)
        case .fullDownload(let includeMedia):
            try c.encode("full_download", forKey: .op)
            try c.encode(includeMedia, forKey: .include_media)
        case .isSignedIn:
            try c.encode("is_signed_in", forKey: .op)
        case .logoutSync:
            try c.encode("logout_sync", forKey: .op)
        case .browse(let query, let mode, let sort, let reverse, let offset):
            try c.encode("browse", forKey: .op)
            try c.encode(query, forKey: .query)
            try c.encode(mode, forKey: .mode)
            try c.encode(sort, forKey: .sort)
            try c.encode(reverse, forKey: .reverse)
            try c.encode(offset, forKey: .offset)
        case .cardInfo(let cardId):
            try c.encode("card_info", forKey: .op)
            try c.encode(cardId, forKey: .card_id)
        case .noteTypes:
            try c.encode("note_types", forKey: .op)
        case .noteDraft(let id):
            try c.encode("note_draft", forKey: .op)
            try c.encode(id, forKey: .id)
        case .createNote(let notetypeId, let deckId, let fields, let tags):
            try c.encode("create_note", forKey: .op)
            try c.encode(notetypeId, forKey: .notetype_id)
            try c.encode(deckId, forKey: .deck_id)
            try c.encode(fields, forKey: .fields)
            try c.encode(tags, forKey: .tags)
        case .editNote(let noteId, let notetypeId, let fields, let tags):
            try c.encode("edit_note", forKey: .op)
            try c.encode(noteId, forKey: .note_id)
            try c.encode(notetypeId, forKey: .notetype_id)
            try c.encode(fields, forKey: .fields)
            try c.encode(tags, forKey: .tags)
        case .createDeck(let name):
            try c.encode("create_deck", forKey: .op)
            try c.encode(name, forKey: .name)
        case .renameDeck(let id, let name):
            try c.encode("rename_deck", forKey: .op)
            try c.encode(id, forKey: .id)
            try c.encode(name, forKey: .name)
        case .deleteDeck(let id):
            try c.encode("delete_deck", forKey: .op)
            try c.encode(id, forKey: .id)
        case .getDeckDescription(let id):
            try c.encode("get_deck_description", forKey: .op)
            try c.encode(id, forKey: .id)
        case .setDeckDescription(let id, let description):
            try c.encode("set_deck_description", forKey: .op)
            try c.encode(id, forKey: .id)
            try c.encode(description, forKey: .description)
        case .getDeckConfig(let deckId):
            try c.encode("get_deck_config", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
        case .updateDeckConfig(let deckId, let options):
            try c.encode("update_deck_config", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
            try c.encode(options, forKey: .options)
        case .optimizeFsrs(let deckId):
            try c.encode("optimize_fsrs", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
        case .listPresets:
            try c.encode("list_presets", forKey: .op)
        case .createPreset(let name, let cloneFromId):
            try c.encode("create_preset", forKey: .op)
            try c.encode(name, forKey: .name)
            try c.encodeIfPresent(cloneFromId, forKey: .clone_from_id)
        case .renamePreset(let presetId, let name):
            try c.encode("rename_preset", forKey: .op)
            try c.encode(presetId, forKey: .preset_id)
            try c.encode(name, forKey: .name)
        case .deletePreset(let presetId):
            try c.encode("delete_preset", forKey: .op)
            try c.encode(presetId, forKey: .preset_id)
        case .assignPreset(let deckId, let presetId):
            try c.encode("assign_preset", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
            try c.encode(presetId, forKey: .preset_id)
        case .createFilteredDeck(let config):
            try c.encode("create_filtered_deck", forKey: .op)
            try c.encode(config, forKey: .config)
        case .updateFilteredDeck(let deckId, let config):
            try c.encode("update_filtered_deck", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
            try c.encode(config, forKey: .config)
        case .rebuildFilteredDeck(let deckId):
            try c.encode("rebuild_filtered_deck", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
        case .emptyFilteredDeck(let deckId):
            try c.encode("empty_filtered_deck", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
        case .customStudy(let deckId, let preset):
            try c.encode("custom_study", forKey: .op)
            try c.encode(deckId, forKey: .deck_id)
            try c.encode(preset, forKey: .preset)
        case .buryCards(let cardIds):
            try c.encode("bury_cards", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
        case .buryNotes(let noteIds):
            try c.encode("bury_notes", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
        case .suspendCards(let cardIds):
            try c.encode("suspend_cards", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
        case .suspendNotes(let noteIds):
            try c.encode("suspend_notes", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
        case .unsuspendCards(let cardIds):
            try c.encode("unsuspend_cards", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
        case .setUserFlag(let cardIds, let flag):
            try c.encode("set_user_flag", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
            try c.encode(flag, forKey: .flag)
        case .toggleMark(let noteIds):
            try c.encode("toggle_mark", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
        case .removeNotes(let noteIds):
            try c.encode("remove_notes", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
        case .setDeck(let cardIds, let deckId):
            try c.encode("set_deck", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
            try c.encode(deckId, forKey: .deck_id)
        case .forgetCards(let cardIds, let restoreOriginalPosition, let resetCounts):
            try c.encode("forget_cards", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
            try c.encode(restoreOriginalPosition, forKey: .restore_original_position)
            try c.encode(resetCounts, forKey: .reset_counts)
        case .setDueDate(let cardIds, let days):
            try c.encode("set_due_date", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
            try c.encode(days, forKey: .days)
        case .addTags(let noteIds, let tags):
            try c.encode("add_tags", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
            try c.encode(tags, forKey: .tags)
        case .removeTags(let noteIds, let tags):
            try c.encode("remove_tags", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
            try c.encode(tags, forKey: .tags)
        case .repositionCards(let cardIds, let start, let step, let randomize, let shiftExisting):
            try c.encode("reposition_cards", forKey: .op)
            try c.encode(cardIds, forKey: .card_ids)
            try c.encode(start, forKey: .start)
            try c.encode(step, forKey: .step)
            try c.encode(randomize, forKey: .randomize)
            try c.encode(shiftExisting, forKey: .shift_existing)
        case .findAndReplace(let noteIds, let search, let replace, let field):
            try c.encode("find_and_replace", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
            try c.encode(search, forKey: .search)
            try c.encode(replace, forKey: .replace)
            try c.encodeIfPresent(field, forKey: .field)
        case .changeNotetypeBulk(let noteIds, let newNotetypeId):
            try c.encode("change_notetype_bulk", forKey: .op)
            try c.encode(noteIds, forKey: .note_ids)
            try c.encode(newNotetypeId, forKey: .new_notetype_id)
        case .allTags:
            try c.encode("all_tags", forKey: .op)
        case .statsSummary(let query, let days):
            try c.encode("stats_summary", forKey: .op)
            try c.encode(query, forKey: .query)
            try c.encode(days, forKey: .days)
        case .studiedToday:
            try c.encode("studied_today", forKey: .op)
        case .checkDatabase:
            try c.encode("check_database", forKey: .op)
        case .createBackup(let backupFolder, let force):
            try c.encode("create_backup", forKey: .op)
            try c.encode(backupFolder, forKey: .backup_folder)
            try c.encode(force, forKey: .force)
        case .addMediaFile(let path):
            try c.encode("add_media_file", forKey: .op)
            try c.encode(path, forKey: .path)
        case .unusedMedia:
            try c.encode("unused_media", forKey: .op)
        case .trashMedia(let files):
            try c.encode("trash_media", forKey: .op)
            try c.encode(files, forKey: .files)
        case .webPayload(let answer, let comparison, let dark):
            try c.encode("web_payload", forKey: .op)
            try c.encode(answer, forKey: .answer)
            try c.encodeIfPresent(comparison, forKey: .comparison)
            try c.encode(dark, forKey: .dark)
        case .themeLoad(let folder):
            try c.encode("theme_load", forKey: .op)
            try c.encode(folder, forKey: .folder)
        case .themeApply(let theme, let folder):
            try c.encode("theme_apply", forKey: .op)
            try c.encode(theme, forKey: .theme)
            try c.encode(folder, forKey: .folder)
        }
    }
}

// MARK: - Study & Card DTOs

enum RatingDTO: String, Codable, CaseIterable {
    case again
    case hard
    case good
    case easy

    var label: String {
        switch self {
        case .again: return "Again"
        case .hard: return "Hard"
        case .good: return "Good"
        case .easy: return "Easy"
        }
    }

    var buttonIndex: Int {
        switch self {
        case .again: return 0
        case .hard: return 1
        case .good: return 2
        case .easy: return 3
        }
    }
}

struct CountsDTO: Codable, Equatable {
    let new: Int
    let learning: Int
    let review: Int

    var total: Int { new + learning + review }
}

struct DeckDTO: Codable, Identifiable, Equatable, Hashable {
    let id: Int64
    let name: String
    let depth: UInt32
    let totalCards: UInt32
    let counts: CountsDTO

    var shortName: String {
        name.components(separatedBy: "::").last ?? name
    }

    enum CodingKeys: String, CodingKey {
        case id, name, depth, counts
        case totalCards = "total_cards"
    }

    func hash(into hasher: inout Hasher) {
        hasher.combine(id)
    }
}

struct StudyViewDTO: Codable {
    let deck: Int64
    let name: String
    let decks: [DeckDTO]
    let counts: CountsDTO
    let completed: Int
    let card: ReviewCardDTO?
    let cardError: String?
    let canUndo: Bool
    let canRedo: Bool
    let undoLabel: String?
    let redoLabel: String?
    let media: String
    let message: String?

    var isEmptyCollection: Bool {
        decks.allSatisfy { $0.totalCards == 0 }
    }

    enum CodingKeys: String, CodingKey {
        case deck, name, decks, counts, completed, card, media, message
        case cardError = "card_error"
        case canUndo = "can_undo"
        case canRedo = "can_redo"
        case undoLabel = "undo_label"
        case redoLabel = "redo_label"
    }
}

struct ReviewCardDTO: Codable {
    let ticket: UInt64
    let cardId: Int64
    let noteId: Int64
    let flag: UInt8
    let marked: Bool
    let deck: String
    let presentation: PresentationDTO
    let intervals: [String]

    enum CodingKeys: String, CodingKey {
        case ticket, flag, marked, deck, presentation, intervals
        case cardId = "card_id"
        case noteId = "note_id"
    }
}

enum PresentationDTO: Codable {
    case native(NativeCardDTO)
    case web(WebCardDTO)

    private enum CodingKeys: String, CodingKey {
        case kind
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try container.decode(String.self, forKey: .kind)
        switch kind {
        case "native":
            self = .native(try NativeCardDTO(from: decoder))
        case "web":
            self = .web(try WebCardDTO(from: decoder))
        default:
            throw DecodingError.dataCorruptedError(
                forKey: .kind,
                in: container,
                debugDescription: "Unknown PresentationDTO kind: \(kind)"
            )
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .native(let card):
            try container.encode("native", forKey: .kind)
            try card.encode(to: encoder)
        case .web(let card):
            try container.encode("web", forKey: .kind)
            try card.encode(to: encoder)
        }
    }

    func sounds(answer: Bool) -> [String] {
        switch self {
        case .native(let card):
            return answer ? card.back.sounds : card.front.sounds
        case .web(let card):
            return answer ? card.backSounds : card.frontSounds
        }
    }
}

// MARK: - NativeCard DTOs

struct NativeCardDTO: Codable {
    let front: NativeFaceDTO
    let back: NativeFaceDTO
    let repeatsFront: Bool
    let style: NativeStyleDTO

    enum CodingKeys: String, CodingKey {
        case front, back, style
        case repeatsFront = "repeats_front"
    }
}

struct NativeFaceDTO: Codable {
    let text: String
    let spans: [NativeSpanDTO]
    let image: String?
    let sounds: [String]
}

struct NativeSpanDTO: Codable {
    let start: Int
    let end: Int
    let bold: Bool
    let italic: Bool
    let underline: Bool
    let strike: Bool
    let cloze: Bool
    let code: Bool
    let sub: Bool
    let sup: Bool
    let heading: Bool
    let quote: Bool
}

enum NativeAlignDTO: String, Codable {
    case left
    case center
    case right
}

struct NativeStyleDTO: Codable {
    let size: Float
    let lineHeight: Float
    let align: NativeAlignDTO
    let font: String
    let textColor: UInt32?
    let background: UInt32?
    let margin: Float?
    let padding: Float?
    let clozeColor: UInt32?
    let nightClozeColor: UInt32?

    enum CodingKeys: String, CodingKey {
        case size, align, font, background, margin, padding
        case lineHeight = "line_height"
        case textColor = "text_color"
        case clozeColor = "cloze_color"
        case nightClozeColor = "night_cloze_color"
    }
}

// MARK: - WebCard DTOs

struct TtsSpecDTO: Codable {
    let fieldText: String
    let lang: String
    let speed: Float

    enum CodingKeys: String, CodingKey {
        case lang, speed
        case fieldText = "field_text"
    }
}

struct WebCardDTO: Codable {
    let front: String
    let back: String
    let css: String
    let templateNumber: UInt32
    let hasTyping: Bool
    let frontSounds: [String]
    let backSounds: [String]
    let frontTts: [TtsSpecDTO]
    let backTts: [TtsSpecDTO]
    let hasHints: Bool

    enum CodingKeys: String, CodingKey {
        case front, back, css
        case templateNumber = "template_number"
        case hasTyping = "has_typing"
        case frontSounds = "front_sounds"
        case backSounds = "back_sounds"
        case frontTts = "front_tts"
        case backTts = "back_tts"
        case hasHints = "has_hints"
    }
}

struct CardPayloadDTO: Codable, Equatable {
    let html: String
    let css: String
    let side: String
    let templateNumber: UInt32
    let dark: Bool
    let needsMathjax: Bool
    let needsImageOcclusion: Bool

    enum CodingKeys: String, CodingKey {
        case html, css, side, dark
        case templateNumber = "template_number"
        case needsMathjax = "needs_mathjax"
        case needsImageOcclusion = "needs_image_occlusion"
    }
}

// MARK: - Browse & Note DTOs

enum BrowseModeDTO: String, Codable, CaseIterable {
    case cards
    case notes

    var label: String {
        switch self {
        case .cards: return "Cards"
        case .notes: return "Notes"
        }
    }
}

enum SortModeDTO: String, Codable, CaseIterable {
    case none
    case sortField = "sort_field"
    case deck
    case tags
    case interval

    var label: String {
        switch self {
        case .none: return "Default"
        case .sortField: return "Sort Field"
        case .deck: return "Deck"
        case .tags: return "Tags"
        case .interval: return "Interval"
        }
    }
}

enum BrowseCardStateDTO: String, Codable {
    case new
    case learning
    case review
    case relearning

    var label: String {
        rawValue.capitalized
    }
}

struct BrowseRowDTO: Codable, Identifiable {
    let key: Int64
    let noteId: Int64
    let title: String
    let detail: String
    let deckName: String
    let state: BrowseCardStateDTO
    let due: Int64
    let interval: Int32
    let flag: UInt8
    let suspended: Bool
    let buried: Bool
    let tags: String

    var id: Int64 { key }

    enum CodingKeys: String, CodingKey {
        case key, title, detail, state, due, interval, flag, suspended, buried, tags
        case noteId = "note_id"
        case deckName = "deck_name"
    }
}

struct BrowsePageDTO: Codable {
    let rows: [BrowseRowDTO]
    let total: Int
    let offset: Int
}

struct NoteTypeChoiceDTO: Codable, Identifiable, Hashable {
    let id: Int64
    let name: String
    let fields: [String]
}

struct NoteDraftDTO: Codable {
    let id: Int64
    let model: NoteTypeChoiceDTO
    let fields: [String]
    let tags: String
}

struct CardRevlogEntryDTO: Codable, Identifiable {
    let time: Int64
    let reviewKind: Int32
    let buttonChosen: UInt32
    let intervalSecs: UInt64
    let lastIntervalSecs: UInt64
    let ease: UInt32
    let takenSecs: Float
    let stability: Float?
    let difficulty: Float?

    var id: Int64 { time }

    enum CodingKeys: String, CodingKey {
        case time, ease, stability, difficulty
        case reviewKind = "review_kind"
        case buttonChosen = "button_chosen"
        case intervalSecs = "interval_secs"
        case lastIntervalSecs = "last_interval_secs"
        case takenSecs = "taken_secs"
    }
}

struct CardInfoDTO: Codable {
    let cardId: Int64
    let noteId: Int64
    let deck: String
    let originalDeck: String?
    let added: Int64
    let firstReview: Int64?
    let latestReview: Int64?
    let dueDate: Int64?
    let duePosition: Int32?
    let interval: UInt32
    let ease: UInt32
    let reviews: UInt32
    let lapses: UInt32
    let averageSecs: Float
    let totalSecs: Float
    let cardType: String
    let notetype: String
    let stability: Float?
    let difficulty: Float?
    let fsrsRetrievability: Float?
    let fsrsEnabled: Bool
    let desiredRetention: Float?
    let fsrsParams: [Float]
    let preset: String
    let revlog: [CardRevlogEntryDTO]

    enum CodingKeys: String, CodingKey {
        case deck, added, interval, ease, reviews, lapses, notetype, stability, difficulty, preset, revlog
        case cardId = "card_id"
        case noteId = "note_id"
        case originalDeck = "original_deck"
        case firstReview = "first_review"
        case latestReview = "latest_review"
        case dueDate = "due_date"
        case duePosition = "due_position"
        case averageSecs = "average_secs"
        case totalSecs = "total_secs"
        case cardType = "card_type"
        case fsrsRetrievability = "fsrs_retrievability"
        case fsrsEnabled = "fsrs_enabled"
        case desiredRetention = "desired_retention"
        case fsrsParams = "fsrs_params"
    }
}

// MARK: - Deck Config, Presets, Filtered, Custom Study

struct DeckPresetDTO: Codable, Identifiable, Hashable {
    let id: Int64
    let name: String
    let useCount: UInt32

    enum CodingKeys: String, CodingKey {
        case id, name
        case useCount = "use_count"
    }
}

struct DeckOptionsDTO: Codable {
    var presetId: Int64
    var presetName: String
    var newPerDay: UInt32
    var reviewsPerDay: UInt32
    var learnSteps: [Float]
    var relearnSteps: [Float]
    var fsrsEnabled: Bool
    var fsrsReschedule: Bool
    var desiredRetention: Float
    var fsrsParams: [Float]
    var buryNew: Bool
    var buryReviews: Bool
    var buryInterday: Bool
    var maxInterval: UInt32
    var startingEase: Float
    var leechThreshold: UInt32
    var leechAction: Int32
    var newGatherOrder: Int32
    var newSortOrder: Int32
    var reviewSortOrder: Int32
    var timerLimit: UInt32
    var showTimer: Bool

    enum CodingKeys: String, CodingKey {
        case presetId = "preset_id"
        case presetName = "preset_name"
        case newPerDay = "new_per_day"
        case reviewsPerDay = "reviews_per_day"
        case learnSteps = "learn_steps"
        case relearnSteps = "relearn_steps"
        case fsrsEnabled = "fsrs_enabled"
        case fsrsReschedule = "fsrs_reschedule"
        case desiredRetention = "desired_retention"
        case fsrsParams = "fsrs_params"
        case buryNew = "bury_new"
        case buryReviews = "bury_reviews"
        case buryInterday = "bury_interday"
        case maxInterval = "max_interval"
        case startingEase = "starting_ease"
        case leechThreshold = "leech_threshold"
        case leechAction = "leech_action"
        case newGatherOrder = "new_gather_order"
        case newSortOrder = "new_sort_order"
        case reviewSortOrder = "review_sort_order"
        case timerLimit = "timer_limit"
        case showTimer = "show_timer"
    }
}

enum CustomStudyCramKindDTO: String, Codable, CaseIterable {
    case due
    case new
    case review
    case all

    var label: String { rawValue.capitalized }
}

enum CustomStudyPresetDTO: Encodable {
    case increaseNewLimit(Int32)
    case increaseReviewLimit(Int32)
    case reviewForgotten(days: UInt32)
    case reviewAhead(days: UInt32)
    case previewNew(days: UInt32)
    case studyByTag(cramKind: CustomStudyCramKindDTO, limit: UInt32, includeTags: [String], excludeTags: [String])

    private enum CodingKeys: String, CodingKey {
        case kind, delta, days, limit
        case cramKind = "cram_kind"
        case includeTags = "include_tags"
        case excludeTags = "exclude_tags"
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .increaseNewLimit(let delta):
            try c.encode("increase_new_limit", forKey: .kind)
            try c.encode(delta, forKey: .delta)
        case .increaseReviewLimit(let delta):
            try c.encode("increase_review_limit", forKey: .kind)
            try c.encode(delta, forKey: .delta)
        case .reviewForgotten(let days):
            try c.encode("review_forgotten", forKey: .kind)
            try c.encode(days, forKey: .days)
        case .reviewAhead(let days):
            try c.encode("review_ahead", forKey: .kind)
            try c.encode(days, forKey: .days)
        case .previewNew(let days):
            try c.encode("preview_new", forKey: .kind)
            try c.encode(days, forKey: .days)
        case .studyByTag(let cramKind, let limit, let includeTags, let excludeTags):
            try c.encode("study_by_tag", forKey: .kind)
            try c.encode(cramKind, forKey: .cramKind)
            try c.encode(limit, forKey: .limit)
            try c.encode(includeTags, forKey: .includeTags)
            try c.encode(excludeTags, forKey: .excludeTags)
        }
    }
}

struct FilteredDeckConfigDTO: Codable {
    var name: String
    var search: String
    var limit: UInt32
    var order: Int32
    var reschedule: Bool
    var secondSearch: FilteredSecondSearchDTO?

    enum CodingKeys: String, CodingKey {
        case name, search, limit, order, reschedule
        case secondSearch = "second_search"
    }
}

struct FilteredSecondSearchDTO: Codable {
    var search: String
    var limit: UInt32
    var order: Int32
}

struct FilteredDeckCreatedDTO: Codable {
    let deckId: Int64
    let view: StudyViewDTO

    enum CodingKeys: String, CodingKey {
        case view
        case deckId = "deck_id"
    }
}

// MARK: - Stats DTO

struct DayCountPoint: Codable, Identifiable {
    let day: Int32
    let count: UInt32
    var id: Int32 { day }

    init(from decoder: Decoder) throws {
        var container = try decoder.unkeyedContainer()
        self.day = try container.decode(Int32.self)
        self.count = try container.decode(UInt32.self)
    }
}

struct BucketCountPoint: Codable, Identifiable {
    let bucket: UInt32
    let count: UInt32
    var id: UInt32 { bucket }

    init(from decoder: Decoder) throws {
        var container = try decoder.unkeyedContainer()
        self.bucket = try container.decode(UInt32.self)
        self.count = try container.decode(UInt32.self)
    }
}

struct StatsSummaryDTO: Codable {
    let days: UInt32
    let studiedTodayCards: UInt32
    let studiedTodaySecs: Float
    let cardCountsNew: UInt32
    let cardCountsLearning: UInt32
    let cardCountsYoung: UInt32
    let cardCountsMature: UInt32
    let cardCountsSuspended: UInt32
    let cardCountsBuried: UInt32
    let trueRetentionYoungPassed: UInt32
    let trueRetentionYoungFailed: UInt32
    let trueRetentionMaturePassed: UInt32
    let trueRetentionMatureFailed: UInt32
    let averageEase: Float
    let averageRetrievability: Float
    let reviewsByDay: [DayCountPoint]
    let calendar: [DayCountPoint]
    let addedByDay: [DayCountPoint]
    let timeByDay: [DayCountPoint]
    let easeCounts: [BucketCountPoint]
    let intervals: [BucketCountPoint]
    let hourlyCounts: [BucketCountPoint]
    let answerButtonsLearning: [UInt32]
    let answerButtonsYoung: [UInt32]
    let answerButtonsMature: [UInt32]

    enum CodingKeys: String, CodingKey {
        case days, calendar, intervals
        case studiedTodayCards = "studied_today_cards"
        case studiedTodaySecs = "studied_today_secs"
        case cardCountsNew = "card_counts_new"
        case cardCountsLearning = "card_counts_learning"
        case cardCountsYoung = "card_counts_young"
        case cardCountsMature = "card_counts_mature"
        case cardCountsSuspended = "card_counts_suspended"
        case cardCountsBuried = "card_counts_buried"
        case trueRetentionYoungPassed = "true_retention_young_passed"
        case trueRetentionYoungFailed = "true_retention_young_failed"
        case trueRetentionMaturePassed = "true_retention_mature_passed"
        case trueRetentionMatureFailed = "true_retention_mature_failed"
        case averageEase = "average_ease"
        case averageRetrievability = "average_retrievability"
        case reviewsByDay = "reviews_by_day"
        case addedByDay = "added_by_day"
        case timeByDay = "time_by_day"
        case easeCounts = "ease_counts"
        case hourlyCounts = "hourly_counts"
        case answerButtonsLearning = "answer_buttons_learning"
        case answerButtonsYoung = "answer_buttons_young"
        case answerButtonsMature = "answer_buttons_mature"
    }
}

// MARK: - Theme & Palette DTOs

enum ThemeDTO: String, Codable, CaseIterable {
    case light
    case dark
    case highContrast = "high-contrast"
    case custom

    var label: String {
        switch self {
        case .light: return "Light"
        case .dark: return "Dark"
        case .highContrast: return "High Contrast"
        case .custom: return "Custom"
        }
    }
}

struct PaletteDTO: Codable {
    let window: UInt32
    let toolbar: UInt32
    let surface: UInt32
    let alternate: UInt32
    let hover: UInt32
    let border: UInt32
    let text: UInt32
    let subdued: UInt32
    let accent: UInt32
    let onAccent: UInt32
    let selected: UInt32
    let new: UInt32
    let learning: UInt32
    let due: UInt32
    let dark: Bool
    let highContrast: Bool

    static let light = PaletteDTO(
        window: 0xF5F5F7,
        toolbar: 0xFFFFFF,
        surface: 0xFFFFFF,
        alternate: 0xE5E5EA,
        hover: 0xE5E5EA,
        border: 0xD1D1D6,
        text: 0x1D1D1F,
        subdued: 0x6E6E73,
        accent: 0x007AFF,
        onAccent: 0xFFFFFF,
        selected: 0xD6E8FF,
        new: 0x007AFF,
        learning: 0xFF3B30,
        due: 0x34C759,
        dark: false,
        highContrast: false
    )

    enum CodingKeys: String, CodingKey {
        case window, toolbar, surface, alternate, hover, border, text, subdued, accent, selected, new, learning, due, dark
        case onAccent = "on_accent"
        case highContrast = "high_contrast"
    }
}

struct ThemeStateDTO: Codable {
    let theme: ThemeDTO
    let palette: PaletteDTO
}
