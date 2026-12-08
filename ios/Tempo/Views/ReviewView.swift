import SwiftUI

struct ReviewView: View {
    @EnvironmentObject private var store: TempoStore
    @Environment(\.dismiss) private var dismiss

    @State private var showCardInfo = false
    @State private var showEditNote = false
    @State private var showSetDueAlert = false
    @State private var dueDaysInput = "0"
    @State private var showCustomStudy = false
    @State private var readTypedAnswer: ((@escaping (String) -> Void) -> Void)?

    private var view: StudyViewDTO? { store.studyView }
    private var card: ReviewCardDTO? { view?.card }

    var body: some View {
        VStack(spacing: 0) {
            if let view {
                headerBar(view)
            }

            Group {
                if let card {
                    cardContent(card)
                        .padding(.horizontal)
                        .padding(.vertical, 8)
                } else {
                    congratsView
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            if let card {
                bottomControls(card)
                    .padding(.horizontal)
                    .padding(.bottom, 12)
            }
        }
        .background(Color(rgbHex: store.palette.window).ignoresSafeArea())
        .navigationTitle(view?.name ?? "Study")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button {
                    Task { await store.undo() }
                } label: {
                    Label(view?.undoLabel ?? "Undo", systemImage: "arrow.uturn.backward")
                }
                .disabled(!(view?.canUndo ?? false))

                if let card {
                    Button {
                        Task { await store.toggleMark() }
                    } label: {
                        Image(systemName: card.marked ? "star.fill" : "star")
                            .foregroundStyle(card.marked ? .yellow : .primary)
                    }

                    flagMenu(currentFlag: card.flag)

                    moreActionsMenu(card: card)
                }
            }
        }
        .sheet(isPresented: $showCardInfo) {
            if let card {
                CardInfoView(cardId: card.cardId)
            }
        }
        .sheet(isPresented: $showEditNote) {
            if let card {
                AddEditNoteView(mode: .edit(noteId: card.noteId))
            }
        }
        .sheet(isPresented: $showCustomStudy) {
            if let view {
                CustomStudySheet(deckId: view.deck, deckName: view.name)
            }
        }
        .alert("Set Due Date", isPresented: $showSetDueAlert) {
            TextField("Days (e.g. 0, 5, 3-7!)", text: $dueDaysInput)
            Button("Apply") {
                Task { await store.setDueDateCurrentCard(days: dueDaysInput) }
            }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func headerBar(_ view: StudyViewDTO) -> some View {
        HStack(spacing: 16) {
            Label("\(view.counts.new)", systemImage: "sparkle")
                .foregroundStyle(Color(rgbHex: store.palette.new))
            Label("\(view.counts.learning)", systemImage: "clock")
                .foregroundStyle(Color(rgbHex: store.palette.learning))
            Label("\(view.counts.review)", systemImage: "checkmark.circle")
                .foregroundStyle(Color(rgbHex: store.palette.due))
            Spacer()
            Text("Done: \(view.completed)")
                .foregroundStyle(.secondary)
        }
        .font(.caption.monospacedDigit().weight(.semibold))
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(Color(rgbHex: store.palette.toolbar))
    }

    @ViewBuilder
    private func cardContent(_ card: ReviewCardDTO) -> some View {
        switch card.presentation {
        case .native(let nativeCard):
            NativeCardView(
                card: nativeCard,
                showingAnswer: store.showingAnswer,
                mediaDirectory: store.mediaDirectoryURL,
                palette: store.palette
            ) { sound in
                store.audioPlayer.playSingle(filename: sound, mediaDirectory: store.mediaDirectoryURL)
            }
        case .web:
            WebCardView(
                payload: store.webPayload,
                mediaDirectory: store.mediaDirectoryURL,
                dark: store.palette.dark,
                onRevealAnswer: { typed in
                    Task { await store.revealAnswer(typedInput: typed) }
                },
                onPlaySound: { sound in
                    store.audioPlayer.playSingle(filename: sound, mediaDirectory: store.mediaDirectoryURL)
                },
                onReadTypedAnswerReady: { reader in
                    readTypedAnswer = reader
                }
            )
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .stroke(Color(rgbHex: store.palette.border), lineWidth: 1)
            )
        }
    }

    private func bottomControls(_ card: ReviewCardDTO) -> some View {
        VStack(spacing: 10) {
            let sounds = card.presentation.sounds(answer: store.showingAnswer)
            if !sounds.isEmpty {
                Button {
                    store.replayAudio()
                } label: {
                    Label("Replay Audio", systemImage: "speaker.wave.2.fill")
                        .font(.subheadline)
                }
                .buttonStyle(.bordered)
            }

            if !store.showingAnswer {
                Button {
                    if case .web(let web) = card.presentation, web.hasTyping, let readTypedAnswer {
                        readTypedAnswer { typed in
                            Task { await store.revealAnswer(typedInput: typed) }
                        }
                    } else {
                        Task { await store.revealAnswer() }
                    }
                } label: {
                    Text("Show Answer")
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 10)
                }
                .buttonStyle(.borderedProminent)
            } else {
                HStack(spacing: 8) {
                    ForEach(RatingDTO.allCases, id: \.self) { rating in
                        let interval = rating.buttonIndex < card.intervals.count ? card.intervals[rating.buttonIndex] : ""
                        Button {
                            Task { await store.grade(rating) }
                        } label: {
                            VStack(spacing: 2) {
                                Text(rating.label)
                                    .font(.subheadline.weight(.semibold))
                                if !interval.isEmpty {
                                    Text(interval)
                                        .font(.caption2)
                                        .opacity(0.85)
                                }
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 8)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(ratingColor(rating))
                    }
                }
            }
        }
    }

    private var congratsView: some View {
        VStack(spacing: 16) {
            Image(systemName: "checkmark.seal.fill")
                .font(.system(size: 52))
                .foregroundStyle(Color(rgbHex: store.palette.due))
            Text("Congratulations!")
                .font(.title2.bold())
            Text("You have finished this deck for now.")
                .foregroundStyle(.secondary)
            HStack(spacing: 12) {
                Button("Custom Study") { showCustomStudy = true }
                    .buttonStyle(.bordered)
                Button("Back to Decks") { dismiss() }
                    .buttonStyle(.borderedProminent)
            }
        }
        .padding()
    }

    private func ratingColor(_ rating: RatingDTO) -> Color {
        switch rating {
        case .again: return .red
        case .hard: return .orange
        case .good: return .green
        case .easy: return .blue
        }
    }

    private func flagMenu(currentFlag: UInt8) -> some View {
        Menu {
            ForEach(0..<8, id: \.self) { flag in
                Button {
                    Task { await store.setFlag(UInt8(flag)) }
                } label: {
                    HStack {
                        Text(flag == 0 ? "No Flag" : "Flag \(flag)")
                        if currentFlag == flag {
                            Image(systemName: "checkmark")
                        }
                    }
                }
            }
        } label: {
            Image(systemName: currentFlag == 0 ? "flag" : "flag.fill")
        }
    }

    private func moreActionsMenu(card: ReviewCardDTO) -> some View {
        Menu {
            Button {
                showEditNote = true
            } label: {
                Label("Edit Note", systemImage: "pencil")
            }
            Button {
                showCardInfo = true
            } label: {
                Label("Card Info", systemImage: "info.circle")
            }
            Divider()
            Button {
                Task { await store.buryCurrentCard() }
            } label: {
                Label("Bury Card", systemImage: "eye.slash")
            }
            Button {
                Task { await store.suspendCurrentCard() }
            } label: {
                Label("Suspend Card", systemImage: "pause.circle")
            }
            Button {
                Task { await store.forgetCurrentCard() }
            } label: {
                Label("Forget Card", systemImage: "arrow.counterclockwise")
            }
            Button {
                dueDaysInput = "0"
                showSetDueAlert = true
            } label: {
                Label("Set Due Date...", systemImage: "calendar")
            }
            Divider()
            Button(role: .destructive) {
                Task { await store.deleteCurrentNote() }
            } label: {
                Label("Delete Note", systemImage: "trash")
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
    }
}
