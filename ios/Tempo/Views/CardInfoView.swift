import SwiftUI

struct CardInfoView: View {
    @EnvironmentObject private var store: TempoStore
    @Environment(\.dismiss) private var dismiss

    let cardId: Int64
    @State private var info: CardInfoDTO?

    var body: some View {
        NavigationStack {
            List {
                if let info {
                    Section("Card") {
                        row("Card ID", "\(info.cardId)")
                        row("Note ID", "\(info.noteId)")
                        row("Deck", info.deck)
                        if let original = info.originalDeck {
                            row("Original Deck", original)
                        }
                        row("Note Type", info.notetype)
                        row("Card Type", info.cardType)
                        row("Preset", info.preset)
                    }

                    Section("Scheduling") {
                        row("Interval", "\(info.interval) days")
                        row("Ease", "\(info.ease / 10)%")
                        row("Reviews", "\(info.reviews)")
                        row("Lapses", "\(info.lapses)")
                        row("Average Time", String(format: "%.1fs", info.averageSecs))
                        row("Total Time", String(format: "%.1fs", info.totalSecs))
                    }

                    if info.fsrsEnabled {
                        Section("FSRS") {
                            if let stability = info.stability {
                                row("Stability", String(format: "%.2f days", stability))
                            }
                            if let difficulty = info.difficulty {
                                row("Difficulty", String(format: "%.2f", difficulty))
                            }
                            if let r = info.fsrsRetrievability {
                                row("Retrievability", String(format: "%.1f%%", r * 100))
                            }
                            if let target = info.desiredRetention {
                                row("Desired Retention", String(format: "%.0f%%", target * 100))
                            }
                        }
                    }

                    if !info.revlog.isEmpty {
                        Section("Review History (\(info.revlog.count))") {
                            ForEach(info.revlog) { entry in
                                HStack {
                                    Text(formatDate(entry.time))
                                        .font(.caption)
                                    Spacer()
                                    Text("Btn \(entry.buttonChosen)")
                                        .font(.caption.monospacedDigit())
                                    Text(String(format: "%.1fs", entry.takenSecs))
                                        .font(.caption.monospacedDigit())
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                } else {
                    ProgressView("Loading card info...")
                }
            }
            .navigationTitle("Card Info")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .task(id: cardId) {
                do {
                    info = try await store.run(.cardInfo(cardId: cardId))
                } catch {
                    store.errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func row(_ title: String, _ value: String) -> some View {
        HStack {
            Text(title)
                .foregroundStyle(.secondary)
            Spacer()
            Text(value)
                .multilineTextAlignment(.trailing)
        }
    }

    private func formatDate(_ epochSecs: Int64) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(epochSecs))
        return date.formatted(date: .abbreviated, time: .shortened)
    }
}
