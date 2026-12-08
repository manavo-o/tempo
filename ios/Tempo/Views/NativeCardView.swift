import SwiftUI
import UIKit

/// Fast-path native SwiftUI renderer for pre-parsed Rust `NativeCardDTO`.
struct NativeCardView: View {
    let card: NativeCardDTO
    let showingAnswer: Bool
    let mediaDirectory: URL
    let palette: PaletteDTO
    let onPlaySound: (String) -> Void

    private var cardBackground: Color {
        if let bg = card.style.background {
            return Color(rgbHex: bg)
        }
        return Color(rgbHex: palette.surface)
    }

    private var cardTextColor: Color {
        if let fg = card.style.textColor {
            return Color(rgbHex: fg)
        }
        return Color(rgbHex: palette.text)
    }

    private var clozeColor: Color {
        if palette.dark, let night = card.style.nightClozeColor {
            return Color(rgbHex: night)
        }
        if !palette.dark, let day = card.style.clozeColor {
            return Color(rgbHex: day)
        }
        return Color(rgbHex: palette.accent)
    }

    private var textAlignment: TextAlignment {
        switch card.style.align {
        case .left: return .leading
        case .center: return .center
        case .right: return .trailing
        }
    }

    private var horizontalAlignment: HorizontalAlignment {
        switch card.style.align {
        case .left: return .leading
        case .center: return .center
        case .right: return .trailing
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: horizontalAlignment, spacing: 16) {
                if !showingAnswer {
                    faceView(card.front)
                } else if card.repeatsFront {
                    faceView(card.front)
                    Divider()
                        .overlay(Color(rgbHex: palette.border))
                        .padding(.vertical, 4)
                    faceView(card.back)
                } else {
                    faceView(card.back)
                }
            }
            .frame(maxWidth: .infinity, alignment: Alignment(horizontal: horizontalAlignment, vertical: .top))
            .padding(CGFloat(card.style.padding ?? 20))
        }
        .background(cardBackground)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(Color(rgbHex: palette.border), lineWidth: 1)
        )
    }

    @ViewBuilder
    private func faceView(_ face: NativeFaceDTO) -> some View {
        VStack(alignment: horizontalAlignment, spacing: 12) {
            if !face.text.isEmpty {
                Text(buildAttributedString(for: face))
                    .multilineTextAlignment(textAlignment)
                    .lineSpacing(max(0, CGFloat(card.style.lineHeight - card.style.size)))
                    .textSelection(.enabled)
            }

            if let imageName = face.image, !imageName.isEmpty {
                localImageView(filename: imageName)
            }

            if !face.sounds.isEmpty {
                HStack(spacing: 8) {
                    ForEach(face.sounds, id: \.self) { sound in
                        Button {
                            onPlaySound(sound)
                        } label: {
                            Label("Play Audio", systemImage: "speaker.wave.2.fill")
                                .font(.caption.weight(.medium))
                        }
                        .buttonStyle(.bordered)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func localImageView(filename: String) -> some View {
        let url = mediaDirectory.appendingPathComponent(filename)
        if let uiImage = UIImage(contentsOfFile: url.path) {
            Image(uiImage: uiImage)
                .resizable()
                .scaledToFit()
                .frame(maxHeight: 320)
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
    }

    private func buildAttributedString(for face: NativeFaceDTO) -> AttributedString {
        var result = AttributedString(face.text)
        let baseSize = CGFloat(card.style.size)
        let baseFontName = card.style.font
        result.foregroundColor = cardTextColor
        result.font = .custom(baseFontName, size: baseSize)

        let utf8 = face.text.utf8
        for span in face.spans {
            guard span.start <= span.end,
                  span.end <= utf8.count,
                  let startUTF8 = utf8.index(utf8.startIndex, offsetBy: span.start, limitedBy: utf8.endIndex),
                  let endUTF8 = utf8.index(utf8.startIndex, offsetBy: span.end, limitedBy: utf8.endIndex),
                  let startStrIdx = String.Index(startUTF8, within: face.text),
                  let endStrIdx = String.Index(endUTF8, within: face.text),
                  let attrStart = AttributedString.Index(startStrIdx, within: result),
                  let attrEnd = AttributedString.Index(endStrIdx, within: result),
                  attrStart < attrEnd
            else { continue }

            let range = attrStart..<attrEnd
            var fontSize = baseSize
            if span.heading {
                fontSize = baseSize * 1.25
            } else if span.sub || span.sup {
                fontSize = baseSize * 0.78
            }

            if span.code {
                result[range].font = .system(size: fontSize * 0.92, design: .monospaced)
                result[range].backgroundColor = Color(rgbHex: palette.alternate).opacity(0.6)
            } else {
                var font: Font = .custom(baseFontName, size: fontSize)
                if span.bold || span.heading || span.cloze {
                    font = font.bold()
                }
                if span.italic || span.quote {
                    font = font.italic()
                }
                result[range].font = font
            }

            if span.underline {
                result[range].underlineStyle = .single
            }
            if span.strike {
                result[range].strikethroughStyle = .single
            }
            if span.cloze {
                result[range].foregroundColor = clozeColor
            } else if span.quote {
                result[range].foregroundColor = Color(rgbHex: palette.subdued)
            }
            if span.sub {
                result[range].baselineOffset = -fontSize * 0.25
            } else if span.sup {
                result[range].baselineOffset = fontSize * 0.35
            }
        }
        return result
    }
}
