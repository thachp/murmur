import AVFoundation
import SwiftUI

/// What `words.pack` can write down. Each in its own words, for whoever can't read the rest.
enum Tongue: String, CaseIterable, Identifiable {
    case en, es, it, pt
    var id: Self { self }
    var name: String { switch self { case .en: "English"; case .es: "Español"; case .it: "Italiano"; case .pt: "Português" } }
    /// The phone's own language, if it's one of these.
    static var usual: Tongue { Locale.preferredLanguages.first.flatMap { Tongue(rawValue: String($0.prefix { $0 != "-" && $0 != "_" })) } ?? .en }
}

/// Typing by speaking. The sound stays in memory, becomes text on this phone, and is gone.
@MainActor @Observable
final class Ear {
    enum Doing { case nothing, listening, writing }
    private(set) var doing = Doing.nothing
    private(set) var seconds = 0
    static let longest = 60
    @ObservationIgnored private let engine = AVAudioEngine()
    @ObservationIgnored private var heard: Heard?
    @ObservationIgnored private var voice: Task<Voice, Error>?
    @ObservationIgnored private var clock: Task<Void, Never>?

    func start(_ model: Model, full: @escaping () -> Void) {
        guard doing == .nothing else { return }
        switch AVAudioApplication.shared.recordPermission {
        case .undetermined: Task { _ = await AVAudioApplication.requestRecordPermission() }; return
        case .denied: return model.say("Turn on the microphone for Crowdhum in Settings to type by speaking.")
        default: break
        }
        do {
            let s = AVAudioSession.sharedInstance()
            try s.setCategory(.record, mode: .measurement)
            try s.setActive(true)
            let from = engine.inputNode.outputFormat(forBus: 0)
            guard from.sampleRate > 0, let h = Heard(from: from) else { return model.say("The microphone didn't start.") }
            engine.inputNode.installTap(onBus: 0, bufferSize: 4096, format: from, block: h.block())
            heard = h
            try engine.start()
        } catch { end(); return model.say("The microphone didn't start.") }
        doing = .listening
        seconds = 0
        // Ready by the time they've finished speaking.
        voice = Task.detached(priority: .userInitiated) {
            try Self.load()
        }
        clock = Task {
            while !Task.isCancelled { try? await Task.sleep(for: .seconds(1)); if Task.isCancelled { return }; seconds += 1; if seconds >= Self.longest { return full() } }
        }
    }
    private nonisolated static func load() throws -> Voice {
        guard let w = Bundle.main.path(forResource: "words", ofType: "pack"), let s = Bundle.main.path(forResource: "speech", ofType: "pack") else { throw Oops.Say(text: "The files for voice typing are missing.") }
        return try Voice.load(words: w, speech: s)
    }
    #if DEBUG
    /// For the simulated phone, which has no voice to listen to: a sound file in, a text file out.
    nonisolated static func tryVoice(_ path: String) {
        let said = (try? Data(contentsOf: URL(filePath: path))).map { d in (try? load().text(sound: d.dropFirst(78), language: "en")) ?? "failed" } ?? "no file"
        try? said.write(toFile: path + ".txt", atomically: true, encoding: .utf8)
    }
    #endif
    /// Stop listening. The words, or nil if there weren't any.
    func finish(_ model: Model) async -> String? {
        guard doing == .listening, let voice, let sound = heard?.done() else { return nil }
        end()
        doing = .writing
        defer { doing = .nothing }
        do {
            let v = try await voice.value, tongue = model.tongue
            let t = try await Task.detached(priority: .userInitiated) { try v.text(sound: sound, language: tongue.rawValue) }.value
            if t.isEmpty { model.say("No \(tongue.name) words heard. Hold the button while you speak. You can change the language in Settings.") }
            return t.isEmpty ? nil : t
        } catch { model.tell(error); return nil }
    }
    func cancel() { guard doing == .listening else { return }; end(); doing = .nothing }
    private func end() {
        clock?.cancel()
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        heard = nil
        voice = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}

/// Collects sound in the form the core wants. Filled from the audio system's own thread.
private final class Heard: @unchecked Sendable {
    private let lock = NSLock()
    private var data = Data(capacity: 32_000 * (Ear.longest + 2))
    private let to = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)!
    private let change: AVAudioConverter
    init?(from: AVAudioFormat) { guard let c = AVAudioConverter(from: from, to: to) else { return nil }; change = c }
    /// Made here, so it isn't tied to the screen's thread. It runs on the audio system's.
    func block() -> AVAudioNodeTapBlock { { b, _ in self.take(b) } }
    func take(_ b: AVAudioPCMBuffer) {
        guard let out = AVAudioPCMBuffer(pcmFormat: to, frameCapacity: AVAudioFrameCount(Double(b.frameLength) * 16_000 / b.format.sampleRate) + 64) else { return }
        var given = false
        change.convert(to: out, error: nil) { _, status in
            if given { status.pointee = .noDataNow; return nil }
            given = true
            status.pointee = .haveData
            return b
        }
        guard let p = out.int16ChannelData?[0], out.frameLength > 0 else { return }
        lock.withLock { data.append(UnsafeBufferPointer(start: p, count: Int(out.frameLength))) }
    }
    func done() -> Data { lock.withLock { defer { data.resetBytes(in: 0..<data.count); data = Data() }; return Data(data) } }
}

/// Hold it while speaking, or tap once to start and once to stop.
struct Mic: View {
    @Environment(Model.self) private var model
    let ear: Ear, on: Bool
    let words: (String) -> Void
    @State private var since: Date?
    var body: some View {
        let busy = ear.doing == .listening
        ZStack {
            if ear.doing == .writing { ProgressView() } else { Image(systemName: busy ? "stop.fill" : "mic").font(busy ? .subheadline.bold() : .title3) }
        }
        .frame(width: 32, height: 32).foregroundStyle(busy ? Color.onCoral : Color.quiet).background(busy ? Color.coral : Color.clear, in: .circle).scaleEffect(busy && since != nil ? 1.25 : 1)
        .frame(width: 44, height: 48).contentShape(.rect)
        .animation(.snappy, value: since)
        .opacity(on ? 1 : 0.4)
        .gesture(DragGesture(minimumDistance: 0).onChanged { _ in
            guard on, since == nil else { return }
            since = .now
            if ear.doing == .nothing { ear.start(model, full: stop) } else { stop() }
        }.onEnded { _ in
            // A quick tap leaves it on.
            if let s = since, s.timeIntervalSinceNow < -0.6 { stop() }
            since = nil
        })
        .accessibilityElement().accessibilityLabel(busy ? "Stop and write it down" : "Type by speaking").accessibilityAddTraits(.isButton)
        .accessibilityAction { if !on { return }; if busy { stop() } else { ear.start(model, full: stop) } }
    }
    private func stop() { Task { if let t = await ear.finish(model) { words(t) } } }
}
