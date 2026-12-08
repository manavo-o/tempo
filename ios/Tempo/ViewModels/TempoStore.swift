import Foundation
import SwiftUI

enum SidebarDestination: String, CaseIterable, Identifiable {
    case decks = "Decks"
    case browse = "Browse"
    case stats = "Stats"
    case sync = "Sync"
    case preferences = "Preferences"

    var id: String { rawValue }

    var systemImage: String {
        switch self {
        case .decks: return "rectangle.stack"
        case .browse: return "magnifyingglass"
        case .stats: return "chart.bar"
        case .sync: return "arrow.triangle.2.circlepath"
        case .preferences: return "gearshape"
        }
    }
}

@MainActor
final class TempoStore: ObservableObject {
    @Published private(set) var studyView: StudyViewDTO?
    @Published private(set) var isLoading = false
    @Published var errorMessage: String?
    @Published var statusMessage: String?

    @Published var showingAnswer = false
    @Published var comparisonHTML: String?
    @Published var typedAnswer = ""
    @Published private(set) var webPayload: CardPayloadDTO?

    @Published var theme: ThemeDTO = .light
    @Published var palette: PaletteDTO = .light
    @Published var autoplay: Bool {
        didSet { UserDefaults.standard.set(autoplay, forKey: "tempo.autoplay") }
    }
    @Published var isSignedIn = false
    @Published var selectedDestination: SidebarDestination = .decks
    @Published var activeDeckForStudy: Int64?

    let audioPlayer = AudioPlayer()
    private let client: TempoClient?
    private var reviewStartTime = Date()

    var collectionURL: URL {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory())
        return docs.appendingPathComponent("tempo.anki2")
    }

    var configDirectoryURL: URL {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? collectionURL.deletingLastPathComponent()
        return appSupport.appendingPathComponent("Tempo", isDirectory: true)
    }

    var mediaDirectoryURL: URL {
        if let media = studyView?.media, !media.isEmpty {
            return URL(fileURLWithPath: media, isDirectory: true)
        }
        return collectionURL.deletingPathExtension().appendingPathExtension("media")
    }

    var mediaDatabaseURL: URL {
        collectionURL.deletingPathExtension().appendingPathExtension("media.db2")
    }

    init() {
        self.autoplay = UserDefaults.standard.object(forKey: "tempo.autoplay") as? Bool ?? true
        do {
            self.client = try TempoClient()
        } catch {
            self.client = nil
            self.errorMessage = error.localizedDescription
        }
    }

    // MARK: - Generic FFI Dispatch

    func run<T: Decodable>(_ request: FfiRequest, as type: T.Type = T.self) async throws -> T {
        guard let client else { throw TempoError.sessionUnavailable }
        return try await Task.detached(priority: .userInitiated) {
            try client.call(request, as: type)
        }.value
    }

    func runVoid(_ request: FfiRequest) async throws {
        guard let client else { throw TempoError.sessionUnavailable }
        try await Task.detached(priority: .userInitiated) {
            try client.callVoid(request)
        }.value
    }

    // MARK: - Collection Lifecycle

    func bootstrapIfNeeded() async {
        guard studyView == nil else { return }
        await loadTheme()
        let exists = FileManager.default.fileExists(atPath: collectionURL.path)
        await openCollection(demo: !exists)
        await refreshSignInStatus()
    }

    func openCollection(demo: Bool) async {
        isLoading = true
        defer { isLoading = false }
        do {
            let path = collectionURL.path
            let view: StudyViewDTO = try await run(
                .open(path: path, create: true, demo: demo)
            )
            await applyStudyView(view, resetAnswer: true)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func refresh() async {
        do {
            let view: StudyViewDTO = try await run(.refresh)
            await applyStudyView(view, resetAnswer: false)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func selectDeck(_ deckId: Int64) async {
        isLoading = true
        defer { isLoading = false }
        do {
            let view: StudyViewDTO = try await run(.selectDeck(id: deckId))
            await applyStudyView(view, resetAnswer: true)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Study & Review

    func revealAnswer(typedInput: String? = nil) async {
        guard let card = studyView?.card else { return }
        let input = typedInput ?? typedAnswer
        if case .web(let web) = card.presentation, web.hasTyping {
            do {
                let cmp: String = try await run(.compareAnswer(ticket: card.ticket, input: input))
                comparisonHTML = cmp
            } catch {
                errorMessage = error.localizedDescription
            }
        }
        showingAnswer = true
        await refreshWebPayloadIfNeeded()
        playCardAudio(answer: true)
    }

    func grade(_ rating: RatingDTO) async {
        guard let card = studyView?.card else { return }
        let elapsedMs = UInt32(max(0, min(Date().timeIntervalSince(reviewStartTime) * 1000, Double(UInt32.max))))
        audioPlayer.stop()
        do {
            let view: StudyViewDTO = try await run(.grade(ticket: card.ticket, rating: rating, milliseconds: elapsedMs))
            await applyStudyView(view, resetAnswer: true)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func undo() async {
        audioPlayer.stop()
        do {
            let view: StudyViewDTO = try await run(.undo)
            await applyStudyView(view, resetAnswer: true)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func redo() async {
        audioPlayer.stop()
        do {
            let view: StudyViewDTO = try await run(.redo)
            await applyStudyView(view, resetAnswer: true)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func setFlag(_ flag: UInt8) async {
        guard let card = studyView?.card else { return }
        await performStudyMutation(.setUserFlag(cardIds: [card.cardId], flag: UInt32(flag)))
    }

    func toggleMark() async {
        guard let card = studyView?.card else { return }
        await performStudyMutation(.toggleMark(noteIds: [card.noteId]))
    }

    func buryCurrentCard() async {
        guard let card = studyView?.card else { return }
        await performStudyMutation(.buryCards(cardIds: [card.cardId]), resetAnswer: true)
    }

    func suspendCurrentCard() async {
        guard let card = studyView?.card else { return }
        await performStudyMutation(.suspendCards(cardIds: [card.cardId]), resetAnswer: true)
    }

    func forgetCurrentCard() async {
        guard let card = studyView?.card else { return }
        await performStudyMutation(.forgetCards(cardIds: [card.cardId], restoreOriginalPosition: true, resetCounts: false), resetAnswer: true)
    }

    func setDueDateCurrentCard(days: String) async {
        guard let card = studyView?.card else { return }
        await performStudyMutation(.setDueDate(cardIds: [card.cardId], days: days), resetAnswer: true)
    }

    func deleteCurrentNote() async {
        guard let card = studyView?.card else { return }
        await performStudyMutation(.removeNotes(noteIds: [card.noteId]), resetAnswer: true)
    }

    func replayAudio() {
        playCardAudio(answer: showingAnswer, force: true)
    }

    private func performStudyMutation(_ request: FfiRequest, resetAnswer: Bool = false) async {
        do {
            let view: StudyViewDTO = try await run(request)
            await applyStudyView(view, resetAnswer: resetAnswer)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func applyStudyView(_ view: StudyViewDTO, resetAnswer: Bool) async {
        let previousCardId = studyView?.card?.cardId
        studyView = view
        if resetAnswer || previousCardId != view.card?.cardId {
            showingAnswer = false
            comparisonHTML = nil
            typedAnswer = ""
            reviewStartTime = Date()
        }
        if let msg = view.message, !msg.isEmpty {
            statusMessage = msg
        }
        await refreshWebPayloadIfNeeded()
        if resetAnswer || previousCardId != view.card?.cardId {
            playCardAudio(answer: false)
        }
    }

    func refreshWebPayloadIfNeeded() async {
        guard let card = studyView?.card, case .web = card.presentation else {
            webPayload = nil
            return
        }
        do {
            let payload: CardPayloadDTO = try await run(
                .webPayload(
                    answer: showingAnswer,
                    comparison: comparisonHTML,
                    dark: palette.dark
                )
            )
            webPayload = payload
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func playCardAudio(answer: Bool, force: Bool = false) {
        guard force || autoplay else { return }
        guard let card = studyView?.card else { return }
        let sounds = card.presentation.sounds(answer: answer)
        if !sounds.isEmpty {
            audioPlayer.play(sounds: sounds, mediaDirectory: mediaDirectoryURL)
        }
    }

    // MARK: - Decks, Import/Export, Maintenance

    func createDeck(name: String) async {
        do {
            let view: StudyViewDTO = try await run(.createDeck(name: name))
            await applyStudyView(view, resetAnswer: false)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func renameDeck(deckId: Int64, newName: String) async {
        do {
            let view: StudyViewDTO = try await run(.renameDeck(id: deckId, name: newName))
            await applyStudyView(view, resetAnswer: false)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func deleteDeck(deckId: Int64) async {
        do {
            let view: StudyViewDTO = try await run(.deleteDeck(id: deckId))
            await applyStudyView(view, resetAnswer: false)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func importPackage(url: URL) async {
        isLoading = true
        defer { isLoading = false }
        let accessing = url.startAccessingSecurityScopedResource()
        defer { if accessing { url.stopAccessingSecurityScopedResource() } }
        do {
            if url.pathExtension.lowercased() == "colpkg" {
                let destDir = collectionURL.deletingLastPathComponent().path
                let view: StudyViewDTO = try await run(
                    .restorePackage(packagePath: url.path, parentDir: destDir)
                )
                await applyStudyView(view, resetAnswer: true)
            } else {
                let view: StudyViewDTO = try await run(.importApkg(path: url.path))
                await applyStudyView(view, resetAnswer: true)
            }
            statusMessage = "Imported \(url.lastPathComponent)"
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func checkDatabase() async {
        do {
            let problems: [String] = try await run(.checkDatabase)
            statusMessage = problems.isEmpty ? "Database is healthy." : problems.joined(separator: "\n")
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func createBackup() async {
        do {
            let dir = configDirectoryURL.appendingPathComponent("Backups", isDirectory: true).path
            let created: Bool = try await run(.createBackup(backupFolder: dir, force: true))
            statusMessage = created ? "Backup created." : "Backup skipped (up to date)."
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Sync & Theme

    func refreshSignInStatus() async {
        do {
            isSignedIn = try await run(.isSignedIn, as: Bool.self)
        } catch {
            isSignedIn = false
        }
    }

    func loadTheme() async {
        do {
            let state: ThemeStateDTO = try await run(.themeLoad(folder: configDirectoryURL.path))
            theme = state.theme
            palette = state.palette
        } catch {
            theme = .light
            palette = .light
        }
    }

    func applyTheme(_ newTheme: ThemeDTO) async {
        do {
            let state: ThemeStateDTO = try await run(.themeApply(theme: newTheme, folder: configDirectoryURL.path))
            theme = state.theme
            palette = state.palette
            await refreshWebPayloadIfNeeded()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func performAndRefresh(_ work: () async throws -> Void) async {
        do {
            try await work()
            await refresh()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Color Helper

extension Color {
    init(rgbHex: UInt32) {
        let r = Double((rgbHex >> 16) & 0xFF) / 255.0
        let g = Double((rgbHex >> 8) & 0xFF) / 255.0
        let b = Double(rgbHex & 0xFF) / 255.0
        self.init(red: r, green: g, blue: b)
    }
}
