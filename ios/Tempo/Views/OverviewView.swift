import SwiftUI

struct OverviewView: View {
    @EnvironmentObject private var store: TempoStore
    let deckId: Int64
    let deckName: String

    @State private var descriptionText = ""
    @State private var showEditDescription = false
    @State private var editedDescription = ""
    @State private var showOptions = false
    @State private var showCustomStudy = false
    @State private var navigateToReview = false

    private var currentDeck: DeckDTO? {
        store.studyView?.decks.first(where: { $0.id == deckId })
    }

    private var counts: CountsDTO {
        currentDeck?.counts ?? store.studyView?.counts ?? CountsDTO(new: 0, learning: 0, review: 0)
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 24) {
                VStack(spacing: 8) {
                    Text(deckName)
                        .font(.title2.bold())
                        .multilineTextAlignment(.center)
                    if let total = currentDeck?.totalCards {
                        Text("\(total) total cards")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(.top, 12)

                HStack(spacing: 16) {
                    statPill(title: "New", count: counts.new, color: Color(rgbHex: store.palette.new))
                    statPill(title: "Learning", count: counts.learning, color: Color(rgbHex: store.palette.learning))
                    statPill(title: "Review", count: counts.review, color: Color(rgbHex: store.palette.due))
                }

                VStack(spacing: 12) {
                    Button {
                        navigateToReview = true
                    } label: {
                        Label(counts.total > 0 ? "Study Now" : "Open Study Screen", systemImage: "play.fill")
                            .font(.headline)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 10)
                    }
                    .buttonStyle(.borderedProminent)

                    HStack(spacing: 12) {
                        Button {
                            showCustomStudy = true
                        } label: {
                            Label("Custom Study", systemImage: "sparkles")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            showOptions = true
                        } label: {
                            Label("Options", systemImage: "slider.horizontal.3")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                    }

                    HStack(spacing: 12) {
                        Button {
                            Task {
                                if let view: StudyViewDTO = try? await store.run(.rebuildFilteredDeck(deckId: deckId)) {
                                    await store.applyStudyView(view, resetAnswer: false)
                                }
                            }
                        } label: {
                            Label("Rebuild", systemImage: "arrow.clockwise")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            Task {
                                if let view: StudyViewDTO = try? await store.run(.emptyFilteredDeck(deckId: deckId)) {
                                    await store.applyStudyView(view, resetAnswer: false)
                                }
                            }
                        } label: {
                            Label("Empty", systemImage: "tray")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                    }
                }
                .frame(maxWidth: 420)

                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("Description")
                            .font(.headline)
                        Spacer()
                        Button("Edit") {
                            editedDescription = descriptionText
                            showEditDescription = true
                        }
                        .font(.subheadline)
                    }
                    if descriptionText.isEmpty {
                        Text("No description.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    } else {
                        Text(descriptionText)
                            .font(.body)
                    }
                }
                .frame(maxWidth: 520, alignment: .leading)
                .padding()
                .background(Color(rgbHex: store.palette.surface), in: RoundedRectangle(cornerRadius: 12))
                .overlay(
                    RoundedRectangle(cornerRadius: 12)
                        .stroke(Color(rgbHex: store.palette.border), lineWidth: 1)
                )
            }
            .padding()
        }
        .navigationTitle("Overview")
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(isPresented: $navigateToReview) {
            ReviewView()
        }
        .task(id: deckId) {
            await loadDescription()
        }
        .sheet(isPresented: $showOptions) {
            DeckOptionsSheet(deckId: deckId, deckName: deckName)
        }
        .sheet(isPresented: $showCustomStudy) {
            CustomStudySheet(deckId: deckId, deckName: deckName)
        }
        .sheet(isPresented: $showEditDescription) {
            NavigationStack {
                Form {
                    TextEditor(text: $editedDescription)
                        .frame(minHeight: 160)
                }
                .navigationTitle("Deck Description")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { showEditDescription = false }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Save") {
                            Task {
                                if let view: StudyViewDTO = try? await store.run(.setDeckDescription(id: deckId, description: editedDescription)) {
                                    await store.applyStudyView(view, resetAnswer: false)
                                }
                                descriptionText = editedDescription
                                showEditDescription = false
                            }
                        }
                    }
                }
            }
        }
    }

    private func statPill(title: String, count: Int, color: Color) -> some View {
        VStack(spacing: 4) {
            Text("\(count)")
                .font(.title2.bold().monospacedDigit())
                .foregroundStyle(color)
            Text(title)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .frame(minWidth: 88)
        .padding(.vertical, 12)
        .background(Color(rgbHex: store.palette.surface), in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .stroke(Color(rgbHex: store.palette.border), lineWidth: 1)
        )
    }

    private func loadDescription() async {
        do {
            descriptionText = try await store.run(.getDeckDescription(id: deckId), as: String.self)
        } catch {
            descriptionText = ""
        }
    }
}
