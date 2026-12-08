import SwiftUI
import UniformTypeIdentifiers

struct DecksView: View {
    @EnvironmentObject private var store: TempoStore
    @State private var searchText = ""
    @State private var showCreateDeck = false
    @State private var newDeckName = ""
    @State private var renamingDeck: DeckDTO?
    @State private var renameText = ""
    @State private var showFilteredDeckSheet = false
    @State private var showAddNoteSheet = false
    @State private var showImporter = false
    @State private var optionsDeck: DeckDTO?
    @State private var customStudyDeck: DeckDTO?
    @State private var selectedDeckForOverview: DeckDTO?

    private var filteredDecks: [DeckDTO] {
        let decks = store.studyView?.decks ?? []
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return decks }
        return decks.filter { $0.name.localizedCaseInsensitiveContains(query) }
    }

    var body: some View {
        List {
            if let view = store.studyView, view.isEmptyCollection {
                emptyCollectionSection
            }

            Section {
                ForEach(filteredDecks) { deck in
                    Button {
                        Task {
                            await store.selectDeck(deck.id)
                            selectedDeckForOverview = deck
                        }
                    } label: {
                        deckRow(deck)
                    }
                    .buttonStyle(.plain)
                    .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                        Button(role: .destructive) {
                            Task { await store.deleteDeck(deckId: deck.id) }
                        } label: {
                            Label("Delete", systemImage: "trash")
                        }
                        Button {
                            renamingDeck = deck
                            renameText = deck.name
                        } label: {
                            Label("Rename", systemImage: "pencil")
                        }
                        .tint(.orange)
                    }
                    .contextMenu {
                        Button {
                            Task {
                                await store.selectDeck(deck.id)
                                selectedDeckForOverview = deck
                            }
                        } label: {
                            Label("Overview", systemImage: "info.circle")
                        }
                        Button {
                            optionsDeck = deck
                        } label: {
                            Label("Deck Options", systemImage: "slider.horizontal.3")
                        }
                        Button {
                            customStudyDeck = deck
                        } label: {
                            Label("Custom Study", systemImage: "sparkles")
                        }
                        Button {
                            renamingDeck = deck
                            renameText = deck.name
                        } label: {
                            Label("Rename", systemImage: "pencil")
                        }
                        Divider()
                        Button(role: .destructive) {
                            Task { await store.deleteDeck(deckId: deck.id) }
                        } label: {
                            Label("Delete Deck", systemImage: "trash")
                        }
                    }
                }
            }
        }
        .searchable(text: $searchText, prompt: "Filter decks")
        .navigationTitle("Decks")
        .navigationDestination(item: $selectedDeckForOverview) { deck in
            OverviewView(deckId: deck.id, deckName: deck.name)
        }
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button {
                    showAddNoteSheet = true
                } label: {
                    Label("Add Note", systemImage: "square.and.pencil")
                }

                Menu {
                    Button {
                        newDeckName = ""
                        showCreateDeck = true
                    } label: {
                        Label("New Deck", systemImage: "folder.badge.plus")
                    }
                    Button {
                        showFilteredDeckSheet = true
                    } label: {
                        Label("New Filtered Deck", systemImage: "line.3.horizontal.decrease.circle")
                    }
                    Divider()
                    Button {
                        showImporter = true
                    } label: {
                        Label("Import .apkg / .colpkg", systemImage: "square.and.arrow.down")
                    }
                    Button {
                        Task { await store.openCollection(demo: true) }
                    } label: {
                        Label("Load Sample Decks", systemImage: "books.vertical")
                    }
                } label: {
                    Label("More", systemImage: "plus.circle")
                }
            }
        }
        .refreshable {
            await store.refresh()
        }
        .alert("New Deck", isPresented: $showCreateDeck) {
            TextField("Deck name (use :: for subdecks)", text: $newDeckName)
            Button("Create") {
                let name = newDeckName.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !name.isEmpty else { return }
                Task { await store.createDeck(name: name) }
            }
            Button("Cancel", role: .cancel) {}
        }
        .alert("Rename Deck", isPresented: Binding(
            get: { renamingDeck != nil },
            set: { if !$0 { renamingDeck = nil } }
        )) {
            TextField("New deck name", text: $renameText)
            Button("Save") {
                if let deck = renamingDeck {
                    let name = renameText.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !name.isEmpty {
                        Task { await store.renameDeck(deckId: deck.id, newName: name) }
                    }
                }
                renamingDeck = nil
            }
            Button("Cancel", role: .cancel) { renamingDeck = nil }
        }
        .sheet(isPresented: $showAddNoteSheet) {
            AddEditNoteView(mode: .add(defaultDeckId: store.studyView?.deck))
        }
        .sheet(isPresented: $showFilteredDeckSheet) {
            FilteredDeckSheet()
        }
        .sheet(item: $optionsDeck) { deck in
            DeckOptionsSheet(deckId: deck.id, deckName: deck.name)
        }
        .sheet(item: $customStudyDeck) { deck in
            CustomStudySheet(deckId: deck.id, deckName: deck.name)
        }
        .fileImporter(
            isPresented: $showImporter,
            allowedContentTypes: [UTType(filenameExtension: "apkg") ?? .data, UTType(filenameExtension: "colpkg") ?? .data],
            allowsMultipleSelection: false
        ) { result in
            if case .success(let urls) = result, let url = urls.first {
                Task { await store.importPackage(url: url) }
            }
        }
    }

    private var emptyCollectionSection: some View {
        Section {
            VStack(alignment: .leading, spacing: 10) {
                Text("Welcome to Tempo")
                    .font(.headline)
                Text("Your collection has no cards yet. Load the sample decks to explore NativeCard, MathJax, Cloze, Type-the-Answer, and Image Occlusion, or import an .apkg / .colpkg file.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                HStack(spacing: 12) {
                    Button("Load Sample Decks") {
                        Task { await store.openCollection(demo: true) }
                    }
                    .buttonStyle(.borderedProminent)
                    Button("Import Package") {
                        showImporter = true
                    }
                    .buttonStyle(.bordered)
                }
            }
            .padding(.vertical, 6)
        }
    }

    private func deckRow(_ deck: DeckDTO) -> some View {
        HStack(spacing: 12) {
            Text(deck.shortName)
                .font(.body.weight(deck.depth == 0 ? .semibold : .regular))
                .padding(.leading, CGFloat(deck.depth) * 16)
                .lineLimit(1)

            Spacer()

            HStack(spacing: 10) {
                countBadge(deck.counts.new, color: Color(rgbHex: store.palette.new))
                countBadge(deck.counts.learning, color: Color(rgbHex: store.palette.learning))
                countBadge(deck.counts.review, color: Color(rgbHex: store.palette.due))
            }
            .font(.subheadline.monospacedDigit().weight(.medium))
        }
        .padding(.vertical, 2)
        .contentShape(Rectangle())
    }

    private func countBadge(_ count: Int, color: Color) -> some View {
        Text("\(count)")
            .foregroundStyle(count > 0 ? color : Color.secondary.opacity(0.45))
            .frame(minWidth: 22, alignment: .trailing)
    }
}
