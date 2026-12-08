import SwiftUI
import UniformTypeIdentifiers

struct AddEditNoteView: View {
    enum Mode {
        case add(defaultDeckId: Int64?)
        case edit(noteId: Int64)
    }

    @EnvironmentObject private var store: TempoStore
    @Environment(\.dismiss) private var dismiss

    let mode: Mode
    var onSaved: (() -> Void)? = nil

    @State private var noteTypes: [NoteTypeChoiceDTO] = []
    @State private var selectedModelId: Int64 = 0
    @State private var selectedDeckId: Int64 = 1
    @State private var fieldValues: [String] = []
    @State private var tagsText = ""
    @State private var isSaving = false
    @State private var showMediaImporter = false
    @State private var targetFieldIndex = 0

    private var currentModel: NoteTypeChoiceDTO? {
        noteTypes.first(where: { $0.id == selectedModelId })
    }

    private var isEditing: Bool {
        if case .edit = mode { return true }
        return false
    }

    var body: some View {
        NavigationStack {
            Form {
                if !isEditing {
                    Section("Destination") {
                        Picker("Deck", selection: $selectedDeckId) {
                            ForEach(store.studyView?.decks ?? []) { deck in
                                Text(deck.name).tag(deck.id)
                            }
                        }
                    }
                }

                Section("Note Type") {
                    Picker("Type", selection: $selectedModelId) {
                        ForEach(noteTypes) { model in
                            Text(model.name).tag(model.id)
                        }
                    }
                    .onChange(of: selectedModelId) { _, _ in
                        resizeFieldsForSelectedModel()
                    }
                }

                if let model = currentModel {
                    Section("Fields") {
                        ForEach(Array(model.fields.enumerated()), id: \.offset) { index, fieldName in
                            VStack(alignment: .leading, spacing: 6) {
                                HStack {
                                    Text(fieldName)
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.secondary)
                                    Spacer()
                                    Button {
                                        targetFieldIndex = index
                                        showMediaImporter = true
                                    } label: {
                                        Label("Attach", systemImage: "paperclip")
                                            .font(.caption)
                                    }
                                    .buttonStyle(.borderless)
                                }
                                TextEditor(text: bindingForField(at: index))
                                    .frame(minHeight: 72)
                            }
                            .padding(.vertical, 4)
                        }
                    }
                }

                Section("Tags") {
                    TextField("Space-separated tags", text: $tagsText)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                }
            }
            .navigationTitle(isEditing ? "Edit Note" : "Add Note")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEditing ? "Save" : "Add") {
                        Task { await save() }
                    }
                    .disabled(isSaving || currentModel == nil)
                }
            }
            .task {
                await loadInitial()
            }
            .fileImporter(
                isPresented: $showMediaImporter,
                allowedContentTypes: [.image, .audio],
                allowsMultipleSelection: false
            ) { result in
                if case .success(let urls) = result, let url = urls.first {
                    Task { await attachMedia(url: url, fieldIndex: targetFieldIndex) }
                }
            }
        }
    }

    private func bindingForField(at index: Int) -> Binding<String> {
        Binding(
            get: { index < fieldValues.count ? fieldValues[index] : "" },
            set: { newValue in
                while fieldValues.count <= index {
                    fieldValues.append("")
                }
                fieldValues[index] = newValue
            }
        )
    }

    private func resizeFieldsForSelectedModel() {
        guard let model = currentModel else { return }
        if fieldValues.count < model.fields.count {
            fieldValues.append(contentsOf: Array(repeating: "", count: model.fields.count - fieldValues.count))
        } else if fieldValues.count > model.fields.count {
            fieldValues = Array(fieldValues.prefix(model.fields.count))
        }
    }

    private func loadInitial() async {
        do {
            let types: [NoteTypeChoiceDTO] = try await store.run(.noteTypes)
            noteTypes = types

            switch mode {
            case .add(let defaultDeckId):
                selectedDeckId = defaultDeckId ?? store.studyView?.decks.first?.id ?? 1
                if let first = types.first {
                    selectedModelId = first.id
                    fieldValues = Array(repeating: "", count: first.fields.count)
                }
            case .edit(let noteId):
                let draft: NoteDraftDTO = try await store.run(.noteDraft(id: noteId))
                selectedModelId = draft.model.id
                fieldValues = draft.fields
                tagsText = draft.tags
            }
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }

    private func attachMedia(url: URL, fieldIndex: Int) async {
        let accessing = url.startAccessingSecurityScopedResource()
        defer { if accessing { url.stopAccessingSecurityScopedResource() } }
        do {
            let storedName: String = try await store.run(
                .addMediaFile(path: url.path)
            )
            let ext = url.pathExtension.lowercased()
            let snippet: String
            if ["mp3", "wav", "m4a", "ogg", "aac", "flac"].contains(ext) {
                snippet = "[sound:\(storedName)]"
            } else {
                snippet = "<img src=\"\(storedName)\">"
            }
            let current = bindingForField(at: fieldIndex).wrappedValue
            bindingForField(at: fieldIndex).wrappedValue = current.isEmpty ? snippet : "\(current)\n\(snippet)"
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }

    private func save() async {
        isSaving = true
        defer { isSaving = false }
        do {
            switch mode {
            case .add:
                let view: StudyViewDTO = try await store.run(
                    .createNote(notetypeId: selectedModelId, deckId: selectedDeckId, fields: fieldValues, tags: tagsText)
                )
                await store.applyStudyView(view, resetAnswer: false)
                store.statusMessage = "Note added"
            case .edit(let noteId):
                let view: StudyViewDTO = try await store.run(
                    .editNote(noteId: noteId, notetypeId: selectedModelId, fields: fieldValues, tags: tagsText)
                )
                await store.applyStudyView(view, resetAnswer: false)
                store.statusMessage = "Note updated"
            }
            onSaved?()
            dismiss()
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}
