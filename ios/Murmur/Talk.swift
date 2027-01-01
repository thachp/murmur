import AVFoundation
import SwiftUI

/// A voice message about to be sent, as small as it will travel.
struct Said { let file: Data, seconds: Int }

/// Sound from the microphone as a small file. It only touches the disk for as long as that takes.
func pack(_ sound: Data) -> Said? {
    let most = Int(talkSeconds()) * 32_000
    let pcm = louder(sound: sound.prefix(most))
    let at = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).m4a")
    defer { try? FileManager.default.removeItem(at: at) }
    guard let form = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true),
          let b = AVAudioPCMBuffer(pcmFormat: form, frameCapacity: AVAudioFrameCount(pcm.count / 2)), let to = b.int16ChannelData?[0], pcm.count > 1 else { return nil }
    b.frameLength = b.frameCapacity
    pcm.withUnsafeBytes { from in UnsafeMutableRawPointer(to).copyMemory(from: from.baseAddress!, byteCount: Int(b.frameLength) * 2) }
    do {
        // Closed, and so complete, at the end of this block.
        do {
            let f = try AVAudioFile(forWriting: at, settings: [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 16_000, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 16_000], commonFormat: .pcmFormatInt16, interleaved: true)
            try f.write(from: b)
        }
        return Said(file: try Data(contentsOf: at), seconds: max(1, Int((Double(pcm.count) / 32_000).rounded())))
    } catch { return nil }
}

/// Plays voice messages, one at a time, straight from memory.
@MainActor @Observable
final class Speaker: NSObject, AVAudioPlayerDelegate {
    static let one = Speaker()
    private(set) var id: String?
    private(set) var going = false
    @ObservationIgnored private var player: AVAudioPlayer?
    /// How far it is, from 0 to 1.
    func done(_ id: String) -> Double { guard id == self.id, let p = player, p.duration > 0 else { return 0 }; return min(1, p.currentTime / p.duration) }
    func tap(_ id: String, _ model: Model) async {
        if id == self.id, let player { if going { player.pause(); going = false } else { going = start(player, model) }; return }
        stop()
        guard let d = await model.photo(id), let p = try? AVAudioPlayer(data: d, fileTypeHint: AVFileType.mp4.rawValue) else { return model.say("This voice message can't be played.") }
        p.delegate = self
        (player, self.id) = (p, id)
        going = start(p, model)
    }
    private func start(_ p: AVAudioPlayer, _ model: Model) -> Bool {
        // In high-risk mode the phone's silent switch keeps it quiet.
        try? AVAudioSession.sharedInstance().setCategory(model.highRisk ? .ambient : .playback)
        try? AVAudioSession.sharedInstance().setActive(true)
        return p.play()
    }
    func stop() {
        guard player != nil else { return }
        player?.stop()
        (player, id, going) = (nil, nil, false)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
    nonisolated func audioPlayerDidFinishPlaying(_ p: AVAudioPlayer, successfully ok: Bool) { Task { @MainActor in self.stop() } }
}

/// A voice message in the chat, or how much of it is here.
struct Spoken: View {
    @Environment(Model.self) private var model
    let line: Line, photo: Photo
    private var here: Bool { photo.have == photo.of }
    private var speaker: Speaker { .one }
    var body: some View {
        let on = speaker.id == line.id, ink = line.mine ? Color.onSky : .paper
        VStack(alignment: .leading, spacing: 6) {
            if here {
                Button { Task { await speaker.tap(line.id, model) } } label: {
                    HStack(spacing: 12) {
                        Image(systemName: on && speaker.going ? "pause.fill" : "play.fill").font(.title3).foregroundStyle(line.mine ? Color.sky : .onSky).frame(width: 44, height: 44).background(line.mine ? Color.onSky : .sky, in: .circle)
                        TimelineView(.animation(minimumInterval: 0.1, paused: !(on && speaker.going))) { _ in
                            let part = speaker.done(line.id)
                            HStack(spacing: 12) {
                                GeometryReader { g in ZStack(alignment: .leading) { Capsule().fill(ink.opacity(0.3)); Capsule().fill(ink).frame(width: g.size.width * part) } }.frame(width: 110, height: 4)
                                Text(time(on ? Int((Double(photo.talk) * (1 - part)).rounded(.up)) : Int(photo.talk))).font(.subheadline).monospacedDigit()
                            }
                        }
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain).accessibilityLabel(on && speaker.going ? "Pause" : "Play voice message, \(photo.talk) seconds")
            } else {
                HStack(spacing: 10) {
                    Image(systemName: photo.lost ? "mic.slash" : "mic").font(.title3)
                    if photo.lost { Text(line.mine ? "This voice message is gone" : "This voice message didn't fully arrive") }
                    else { VStack(alignment: .leading, spacing: 6) { Text("Voice message arriving"); ProgressView(value: Double(photo.have), total: Double(photo.of)) }.frame(width: 170) }
                }
                .font(.subheadline).padding(6)
            }
            if photo.sending > 0 { Text("Sending. Stay close for a few seconds.").font(.footnote) }
        }
        .padding(.trailing, 6)
        // Erased, or another chat.
        .onDisappear { if on { speaker.stop() } }
    }
}
private func time(_ s: Int) -> String { String(format: "%d:%02d", s / 60, s % 60) }
extension Photo {
    /// What it is, for the line above an answer.
    var name: String { talk > 0 ? "Voice message" : video ? "Video" : "Photo" }
}
