import SwiftUI

struct DeckOptionsSheet: View {
    @EnvironmentObject private var store: TempoStore
    @Environment(\.dismiss) private var dismiss

    let deckId: Int64
    let deckName: String

    @State private var options: DeckOptionsDTO?
    @State private var presets: [DeckPresetDTO] = []
    @State private var isSaving = false

    var body: some View {
        NavigationStack {
            Form {
                if let binding = Binding($options) {
                    Section("Preset") {
                        Picker("Active Preset", selection: binding.presetId) {
                            ForEach(presets) { preset in
                                Text("\(preset.name) (\(preset.useCount))").tag(preset.id)
                            }
                        }
                        .onChange(of: binding.wrappedValue.presetId) { _, newPresetId in
                            Task {
                                if let view: StudyViewDTO = try? await store.run(.assignPreset(deckId: deckId, presetId: newPresetId)) {
                                    await store.applyStudyView(view, resetAnswer: false)
                                }
                                await load()
                            }
                        }
                    }

                    Section("Daily Limits") {
                        Stepper("New cards/day: \(binding.wrappedValue.newPerDay)", value: binding.newPerDay, in: 0...9999)
                        Stepper("Max reviews/day: \(binding.wrappedValue.reviewsPerDay)", value: binding.reviewsPerDay, in: 0...9999)
                    }

                    Section("FSRS") {
                        Toggle("Enable FSRS", isOn: binding.fsrsEnabled)
                        if binding.wrappedValue.fsrsEnabled {
                            Toggle("Reschedule cards on change", isOn: binding.fsrsReschedule)
                            VStack(alignment: .leading) {
                                Text("Desired Retention: \(Int(binding.wrappedValue.desiredRetention * 100))%")
                                Slider(value: binding.desiredRetention, in: 0.70...0.99, step: 0.01)
                            }
                            Button("Optimize FSRS Parameters") {
                                Task {
                                    do {
                                        let params: [Float] = try await store.run(.optimizeFsrs(deckId: deckId))
                                        options?.fsrsParams = params
                                        store.statusMessage = "FSRS parameters optimized"
                                    } catch {
                                        store.errorMessage = error.localizedDescription
                                    }
                                }
                            }
                        }
                    }

                    Section("Burying & Timer") {
                        Toggle("Bury new siblings", isOn: binding.buryNew)
                        Toggle("Bury review siblings", isOn: binding.buryReviews)
                        Toggle("Bury interday learning siblings", isOn: binding.buryInterday)
                        Toggle("Show answer timer", isOn: binding.showTimer)
                        Stepper("Max answer seconds: \(binding.wrappedValue.timerLimit)", value: binding.timerLimit, in: 5...3600, step: 5)
                    }

                    Section("Advanced") {
                        Stepper("Max interval (days): \(binding.wrappedValue.maxInterval)", value: binding.maxInterval, in: 1...36500, step: 30)
                        Stepper("Leech threshold: \(binding.wrappedValue.leechThreshold)", value: binding.leechThreshold, in: 1...99)
                    }
                } else {
                    ProgressView("Loading deck options...")
                }
            }
            .navigationTitle(deckName)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await save() }
                    }
                    .disabled(options == nil || isSaving)
                }
            }
            .task {
                await load()
            }
        }
    }

    private func load() async {
        do {
            async let opts: DeckOptionsDTO = store.run(.getDeckConfig(deckId: deckId))
            async let list: [DeckPresetDTO] = store.run(.listPresets)
            options = try await opts
            presets = try await list
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }

    private func save() async {
        guard let options else { return }
        isSaving = true
        defer { isSaving = false }
        do {
            let view: StudyViewDTO = try await store.run(.updateDeckConfig(deckId: deckId, options: options))
            await store.applyStudyView(view, resetAnswer: false)
            store.statusMessage = "Deck options saved"
            dismiss()
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}
