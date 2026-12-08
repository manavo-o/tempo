import SwiftUI

struct CustomStudySheet: View {
    enum Mode: String, CaseIterable, Identifiable {
        case increaseNew = "Increase New Limit"
        case increaseReview = "Increase Review Limit"
        case reviewForgotten = "Review Forgotten"
        case reviewAhead = "Review Ahead"
        case previewNew = "Preview New Cards"
        case studyByTag = "Study by Tag"

        var id: String { rawValue }
    }

    @EnvironmentObject private var store: TempoStore
    @Environment(\.dismiss) private var dismiss

    let deckId: Int64
    let deckName: String

    @State private var mode: Mode = .increaseNew
    @State private var delta: Int32 = 20
    @State private var days: UInt32 = 1
    @State private var cramKind: CustomStudyCramKindDTO = .due
    @State private var cramLimit: UInt32 = 100
    @State private var includeTagsText = ""
    @State private var excludeTagsText = ""
    @State private var isApplying = false

    var body: some View {
        NavigationStack {
            Form {
                Section("Mode") {
                    Picker("Action", selection: $mode) {
                        ForEach(Mode.allCases) { m in
                            Text(m.rawValue).tag(m)
                        }
                    }
                }

                Section("Parameters") {
                    switch mode {
                    case .increaseNew, .increaseReview:
                        Stepper("Increase by: \(delta) cards", value: $delta, in: 1...999, step: 5)
                    case .reviewForgotten, .reviewAhead, .previewNew:
                        Stepper("Days: \(days)", value: $days, in: 1...365)
                    case .studyByTag:
                        Picker("Card State", selection: $cramKind) {
                            ForEach(CustomStudyCramKindDTO.allCases, id: \.self) { kind in
                                Text(kind.label).tag(kind)
                            }
                        }
                        Stepper("Limit: \(cramLimit) cards", value: $cramLimit, in: 1...9999, step: 10)
                        TextField("Include tags (space-separated)", text: $includeTagsText)
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
                        TextField("Exclude tags (space-separated)", text: $excludeTagsText)
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
                    }
                }
            }
            .navigationTitle("Custom Study: \(deckName)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Apply") {
                        Task { await apply() }
                    }
                    .disabled(isApplying)
                }
            }
        }
    }

    private func apply() async {
        isApplying = true
        defer { isApplying = false }

        let preset: CustomStudyPresetDTO
        switch mode {
        case .increaseNew:
            preset = .increaseNewLimit(delta)
        case .increaseReview:
            preset = .increaseReviewLimit(delta)
        case .reviewForgotten:
            preset = .reviewForgotten(days: days)
        case .reviewAhead:
            preset = .reviewAhead(days: days)
        case .previewNew:
            preset = .previewNew(days: days)
        case .studyByTag:
            let inc = includeTagsText.split(separator: " ").map(String.init)
            let exc = excludeTagsText.split(separator: " ").map(String.init)
            preset = .studyByTag(cramKind: cramKind, limit: cramLimit, includeTags: inc, excludeTags: exc)
        }

        do {
            let view: StudyViewDTO = try await store.run(.customStudy(deckId: deckId, preset: preset))
            await store.applyStudyView(view, resetAnswer: true)
            store.statusMessage = "Custom study ready"
            dismiss()
        } catch {
            store.errorMessage = error.localizedDescription
        }
    }
}
