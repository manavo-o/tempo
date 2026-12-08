import AVFoundation
import Foundation

/// Plays local audio files referenced by Anki `[sound:...]` tags and optional TTS specs.
@MainActor
final class AudioPlayer: NSObject, ObservableObject, AVAudioPlayerDelegate {
    @Published private(set) var isPlaying = false

    private var player: AVAudioPlayer?
    private var queue: [URL] = []
    private let synthesizer = AVSpeechSynthesizer()

    func play(sounds: [String], mediaDirectory: URL) {
        stop()
        let urls = sounds.compactMap { filename -> URL? in
            let trimmed = filename.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { return nil }
            let url = mediaDirectory.appendingPathComponent(trimmed)
            return FileManager.default.fileExists(atPath: url.path) ? url : nil
        }
        guard !urls.isEmpty else { return }

        configureSession()
        queue = urls
        playNext()
    }

    func playSingle(filename: String, mediaDirectory: URL) {
        play(sounds: [filename], mediaDirectory: mediaDirectory)
    }

    func speak(text: String, language: String?, rate: Float = 1.0) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        configureSession()
        let utterance = AVSpeechUtterance(string: trimmed)
        if let language, !language.isEmpty {
            utterance.voice = AVSpeechSynthesisVoice(language: language)
        }
        utterance.rate = AVSpeechUtteranceDefaultSpeechRate * min(max(rate, 0.5), 2.0)
        synthesizer.speak(utterance)
    }

    func stop() {
        queue.removeAll()
        player?.stop()
        player = nil
        if synthesizer.isSpeaking {
            synthesizer.stopSpeaking(at: .immediate)
        }
        isPlaying = false
    }

    private func configureSession() {
        #if os(iOS)
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .default, options: [.duckOthers])
        try? session.setActive(true)
        #endif
    }

    private func playNext() {
        guard !queue.isEmpty else {
            isPlaying = false
            return
        }
        let nextURL = queue.removeFirst()
        do {
            let audioPlayer = try AVAudioPlayer(contentsOf: nextURL)
            audioPlayer.delegate = self
            audioPlayer.prepareToPlay()
            audioPlayer.play()
            player = audioPlayer
            isPlaying = true
        } catch {
            playNext()
        }
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in
            self.playNext()
        }
    }

    nonisolated func audioPlayerDecodeErrorDidOccur(_ player: AVAudioPlayer, error: Error?) {
        Task { @MainActor in
            self.playNext()
        }
    }
}
