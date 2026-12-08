import SwiftUI

struct FilteredDeckSheet: View {
    @EnvironmentObject private var store: TempoStore
    @Environment(\.dismiss) private var dismiss

    @State private var name = "Custom Study Session"
    @State private var search = "is:due"
    @State private var limit: UInt32 = 100
    @State private var order: Int32 = 0
    @State private var reschedule = true
    @State private var isCreating = false

    private let orderOptions: [(String, Int32)] = [
        ("Oldest seen first", 0),
        ("Random", 1),
        ("Increasing intervals", 2),
        ("Decreasing intervals", 3),
        ("Most lapses", 4),
        ("Order added", 5),
        ("Order due", 6),
        ("Latest added first", 7),
    ]

    var body: some View {
        NavigationStack {
            Form {
                Section("Filtered Deck") {
                    TextField("Name", text: $name)
                    TextField("Search query (e.g. is:due tag:hard)", text: $search)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Stepper("Limit: \(limit) cards", value: $limit, in: 1...9999, step: 10)
                    Picker("Select cards by", selection: $order) {
                        ForEach(orderOptions, id: \.1) { label, value in
                            Text(label).tag(value)
                        }
                    }
                    Toggle("Reschedule cards based on my answers", isOn: $reschedule)
                }
            }
            .navigationTitle("New Filtered Deck")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Build") {
                        Task { await create() }
                    }
                    .disabled(isCreating || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
    }

    private func create() async {
        isCreating = true
        defer { isCreating = false }
        let config = FilteredDeckConfigDTO(
            name: name.trimmingCharacters(in: .whitespacesAndNewlines),
            search: search,
            limit: limit,
            order: order,
            reschedule: reschedule,
            secondSearch: nil
        )
        do {
            let created: FilteredDeckCreatedDTO = try await store.run(.createFilteredDeck(config: config))
            await store.applyStudyView(created.view, resetAnswer: false)
            store.statusMessage = "Filtered deck created"
            dismiss()
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}
