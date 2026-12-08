import SwiftUI

struct BrowseView: View {
    @EnvironmentObject private var store: TempoStore

    @State private var query = ""
    @State private var mode: BrowseModeDTO = .cards
    @State private var sort: SortModeDTO = .none
    @State private var rows: [BrowseRowDTO] = []
    @State private var total = 0
    @State private var isLoading = false

    @State private var isSelecting = false
    @State private var selectedKeys: Set<Int64> = []
    @State private var inspectedCardId: Int64?
    @State private var editingNoteId: Int64?

    @State private var showTagSheet = false
    @State private var tagActionIsRemove = false
    @State private var tagInput = ""
    @State private var showDeckPicker = false
    @State private var targetDeckId: Int64 = 1
    @State private var showFindReplace = false
    @State private var findText = ""
    @State private var replaceText = ""
    @State private var findRegex = false
    @State private var findMatchCase = false

    private var selectedNoteIds: [Int64] {
        let map = Dictionary(uniqueKeysWithValues: rows.map { ($0.key, $0.noteId) })
        return Array(Set(selectedKeys.compactMap { map[$0] }))
    }

    private var selectedCardIds: [Int64] {
        Array(selectedKeys)
    }

    var body: some View {
        VStack(spacing: 0) {
            controlsBar
            Divider()

            List(selection: isSelecting ? $selectedKeys : .constant([])) {
                Section {
                    ForEach(rows) { row in
                        Button {
                            if isSelecting {
                                if selectedKeys.contains(row.key) {
                                    selectedKeys.remove(row.key)
                                } else {
                                    selectedKeys.insert(row.key)
                                }
                            } else if mode == .cards {
                                inspectedCardId = row.key
                            } else {
                                editingNoteId = row.noteId
                            }
                        } label: {
                            browseRowView(row)
                        }
                        .buttonStyle(.plain)
                        .tag(row.key)
                    }

                    if rows.count < total {
                        Button {
                            Task { await loadPage(offset: rows.count, append: true) }
                        } label: {
                            HStack {
                                Spacer()
                                Text("Load More (\(rows.count) / \(total))")
                                    .font(.subheadline.weight(.medium))
                                Spacer()
                            }
                        }
                    }
                } header: {
                    Text("\(total) \(mode == .cards ? "cards" : "notes")")
                }
            }
            .listStyle(.plain)
        }
        .searchable(text: $query, prompt: "Search Anki syntax (e.g. deck:Default tag:leech)")
        .onSubmit(of: .search) {
            Task { await loadPage(offset: 0, append: false) }
        }
        .onChange(of: mode) { _, _ in
            selectedKeys.removeAll()
            Task { await loadPage(offset: 0, append: false) }
        }
        .onChange(of: sort) { _, _ in
            Task { await loadPage(offset: 0, append: false) }
        }
        .navigationTitle("Browse")
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button(isSelecting ? "Done" : "Select") {
                    isSelecting.toggle()
                    if !isSelecting { selectedKeys.removeAll() }
                }
                if isSelecting && !selectedKeys.isEmpty {
                    bulkMenu
                }
            }
        }
        .task {
            if rows.isEmpty {
                await loadPage(offset: 0, append: false)
            }
        }
        .sheet(item: Binding(
            get: { inspectedCardId.map { IdentifiableInt64(id: $0) } },
            set: { inspectedCardId = $0?.id }
        )) { item in
            CardInfoView(cardId: item.id)
        }
        .sheet(item: Binding(
            get: { editingNoteId.map { IdentifiableInt64(id: $0) } },
            set: { editingNoteId = $0?.id }
        )) { item in
            AddEditNoteView(mode: .edit(noteId: item.id)) {
                Task { await loadPage(offset: 0, append: false) }
            }
        }
        .alert(tagActionIsRemove ? "Remove Tags" : "Add Tags", isPresented: $showTagSheet) {
            TextField("Space-separated tags", text: $tagInput)
            Button("Apply") {
                Task {
                    if tagActionIsRemove {
                        if let view: StudyViewDTO = try? await store.run(.removeTags(noteIds: selectedNoteIds, tags: tagInput)) {
                            await store.applyStudyView(view, resetAnswer: false)
                        }
                    } else {
                        if let view: StudyViewDTO = try? await store.run(.addTags(noteIds: selectedNoteIds, tags: tagInput)) {
                            await store.applyStudyView(view, resetAnswer: false)
                        }
                    }
                    await loadPage(offset: 0, append: false)
                }
            }
            Button("Cancel", role: .cancel) {}
        }
        .sheet(isPresented: $showDeckPicker) {
            NavigationStack {
                Form {
                    Picker("Target Deck", selection: $targetDeckId) {
                        ForEach(store.studyView?.decks ?? []) { deck in
                            Text(deck.name).tag(deck.id)
                        }
                    }
                }
                .navigationTitle("Change Deck")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { showDeckPicker = false }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Move") {
                            Task {
                                if let view: StudyViewDTO = try? await store.run(.setDeck(cardIds: selectedCardIds, deckId: targetDeckId)) {
                                    await store.applyStudyView(view, resetAnswer: false)
                                }
                                showDeckPicker = false
                                await loadPage(offset: 0, append: false)
                            }
                        }
                    }
                }
            }
        }
        .sheet(isPresented: $showFindReplace) {
            NavigationStack {
                Form {
                    TextField("Find", text: $findText)
                    TextField("Replace with", text: $replaceText)
                }
                .navigationTitle("Find & Replace")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { showFindReplace = false }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Replace") {
                            Task {
                                if let view: StudyViewDTO = try? await store.run(
                                    .findAndReplace(
                                        noteIds: selectedNoteIds,
                                        search: findText,
                                        replace: replaceText,
                                        field: nil
                                    )
                                ) {
                                    await store.applyStudyView(view, resetAnswer: false)
                                }
                                showFindReplace = false
                                await loadPage(offset: 0, append: false)
                            }
                        }
                    }
                }
            }
        }
    }

    private var controlsBar: some View {
        HStack {
            Picker("Mode", selection: $mode) {
                ForEach(BrowseModeDTO.allCases, id: \.self) { m in
                    Text(m.label).tag(m)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 180)

            Spacer()

            Picker("Sort", selection: $sort) {
                ForEach(SortModeDTO.allCases, id: \.self) { s in
                    Text(s.label).tag(s)
                }
            }
            .pickerStyle(.menu)
        }
        .padding(.horizontal)
        .padding(.vertical, 8)
    }

    private func browseRowView(_ row: BrowseRowDTO) -> some View {
        HStack(spacing: 10) {
            if isSelecting {
                Image(systemName: selectedKeys.contains(row.key) ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(selectedKeys.contains(row.key) ? Color.accentColor : .secondary)
            }
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(row.title.isEmpty ? "(Empty)" : row.title)
                        .font(.body.weight(.medium))
                        .lineLimit(1)
                    Spacer()
                    if row.suspended {
                        badge("Suspended", color: .yellow)
                    } else if row.buried {
                        badge("Buried", color: .gray)
                    } else {
                        badge(row.state.label, color: stateColor(row.state))
                    }
                }
                if !row.detail.isEmpty {
                    Text(row.detail)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                HStack(spacing: 8) {
                    Text(row.deckName)
                    if !row.tags.isEmpty {
                        Text("• \(row.tags)")
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
        }
        .padding(.vertical, 2)
        .contentShape(Rectangle())
    }

    private var bulkMenu: some View {
        Menu {
            Button("Add Tags...") {
                tagActionIsRemove = false
                tagInput = ""
                showTagSheet = true
            }
            Button("Remove Tags...") {
                tagActionIsRemove = true
                tagInput = ""
                showTagSheet = true
            }
            Button("Find & Replace...") {
                showFindReplace = true
            }
            if mode == .cards {
                Button("Change Deck...") {
                    targetDeckId = store.studyView?.decks.first?.id ?? 1
                    showDeckPicker = true
                }
                Button("Suspend") {
                    Task {
                        if let view: StudyViewDTO = try? await store.run(.suspendCards(cardIds: selectedCardIds)) {
                            await store.applyStudyView(view, resetAnswer: false)
                        }
                        await loadPage(offset: 0, append: false)
                    }
                }
                Button("Unsuspend") {
                    Task {
                        if let view: StudyViewDTO = try? await store.run(.unsuspendCards(cardIds: selectedCardIds)) {
                            await store.applyStudyView(view, resetAnswer: false)
                        }
                        await loadPage(offset: 0, append: false)
                    }
                }
                Button("Bury") {
                    Task {
                        if let view: StudyViewDTO = try? await store.run(.buryCards(cardIds: selectedCardIds)) {
                            await store.applyStudyView(view, resetAnswer: false)
                        }
                        await loadPage(offset: 0, append: false)
                    }
                }
            }
            Divider()
            Button("Delete Selected Notes", role: .destructive) {
                Task {
                    if let view: StudyViewDTO = try? await store.run(.removeNotes(noteIds: selectedNoteIds)) {
                        await store.applyStudyView(view, resetAnswer: false)
                    }
                    selectedKeys.removeAll()
                    await loadPage(offset: 0, append: false)
                }
            }
        } label: {
            Label("Actions (\(selectedKeys.count))", systemImage: "ellipsis.circle")
        }
    }

    private func badge(_ text: String, color: Color) -> some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(color.opacity(0.18), in: Capsule())
            .foregroundStyle(color)
    }

    private func stateColor(_ state: BrowseCardStateDTO) -> Color {
        switch state {
        case .new: return Color(rgbHex: store.palette.new)
        case .learning, .relearning: return Color(rgbHex: store.palette.learning)
        case .review: return Color(rgbHex: store.palette.due)
        }
    }

    private func loadPage(offset: Int, append: Bool) async {
        isLoading = true
        defer { isLoading = false }
        do {
            let page: BrowsePageDTO = try await store.run(
                .browse(query: query, mode: mode, sort: sort, reverse: false, offset: offset)
            )
            if append {
                rows.append(contentsOf: page.rows)
            } else {
                rows = page.rows
            }
            total = page.total
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}

private struct IdentifiableInt64: Identifiable {
    let id: Int64
}
