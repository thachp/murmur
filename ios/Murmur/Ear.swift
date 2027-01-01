import AVFoundation
import SwiftUI

/// The microphone: for typing by speaking, where the sound becomes text on this phone and is gone, and for voice messages.
@MainActor @Observable
final class Ear {
    enum Doing { case nothing, listening, writing }
    private(set) var doing = Doing.nothing
    private(set) var seconds = 0
    /// It's going to be a voice message, rather than text.
    private(set) var talking = false
    var left: Int { (talking ? Int(talkSeconds()) : Self.longest) - seconds }
    static let longest = 60
    @ObservationIgnored private let engine = AVAudioEngine()
    @ObservationIgnored private var heard: Heard?
    @ObservationIgnored private var voice: Task<Voice, Error>?
    @ObservationIgnored private var clock: Task<Void, Never>?

    func start(_ model: Model, full: @escaping () -> Void) {
        guard doing == .nothing else { return }
        switch AVAudioApplication.shared.recordPermission {
        case .undetermined: Task { _ = await AVAudioApplication.requestRecordPermission() }; return
        case .denied: return model.say("Turn on the microphone for Crowdhum in Settings.")
        default: break
        }
        Speaker.one.stop()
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
        (seconds, talking) = (0, false)
        clock = Task {
            while !Task.isCancelled { try? await Task.sleep(for: .seconds(1)); if Task.isCancelled { return }; seconds += 1; if left <= 0 { return full() } }
        }
    }
    /// It's for typing. Ready by the time they've finished speaking.
    func type() { if doing == .listening, voice == nil { voice = Task.detached(priority: .userInitiated) { try Self.load() } } }
    func talk() { if doing == .listening, voice == nil { talking = true } }
    /// Stop listening. The voice message, or nil if it's too short to be one.
    func said(_ model: Model) async -> Said? {
        guard doing == .listening, talking, let sound = heard?.done() else { return nil }
        end()
        doing = .nothing
        guard sound.count > 24_000 else { model.say("That was too short. Hold the microphone while you speak."); return nil }
        let s = await Task.detached(priority: .userInitiated) { pack(sound) }.value
        if s == nil { model.say("That couldn't be recorded. Try again.") }
        return s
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
        type()
        guard doing == .listening, let voice, let sound = heard?.done() else { return nil }
        end()
        doing = .writing
        defer { doing = .nothing }
        do {
            let v = try await voice.value
            let t = try await Task.detached(priority: .userInitiated) { try v.text(sound: sound, language: "en") }.value
            if t.isEmpty { model.say("No words heard. Tap the microphone, then speak.") }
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

/// Tap once to start typing by speaking, and once to stop. Hold it for a voice message, if there's anyone to send one to. Otherwise holding it types too.
struct Mic: View {
    @Environment(Model.self) private var model
    let ear: Ear, on: Bool
    var talk: ((Said) -> Void)?
    let words: (String) -> Void
    @State private var since: Date?
    /// Slid away from it, so it isn't sent.
    @State private var away = false
    @GestureState private var down = false
    var body: some View {
        let busy = ear.doing == .listening
        ZStack {
            if ear.doing == .writing { ProgressView() } else { Image(systemName: busy ? (ear.talking ? "mic.fill" : "stop.fill") : "mic").font(busy ? .subheadline.bold() : .title3) }
        }
        .frame(width: 32, height: 32).foregroundStyle(busy ? Color.onCoral : Color.quiet).background(busy ? Color.coral : Color.clear, in: .circle).scaleEffect(busy && since != nil ? 1.25 : 1)
        .frame(width: 44, height: 48).contentShape(.rect)
        .animation(.snappy, value: since)
        .sensoryFeedback(trigger: ear.talking) { _, on in on && !model.highRisk ? .impact : nil }
        .opacity(on ? 1 : 0.4)
        .gesture(DragGesture(minimumDistance: 0).updating($down) { _, d, _ in d = true }.onChanged { g in
            if since != nil, ear.talking, !away, g.translation.width < -90 { away = true; ear.cancel() }
            guard on, since == nil else { return }
            let now = Date.now
            (since, away) = (now, false)
            if ear.doing == .nothing {
                ear.start(model, full: stop)
                if talk == nil { ear.type() } else { Task { try? await Task.sleep(for: .seconds(0.5)); if since == now { ear.talk() } } }
            } else { stop() }
        }.onEnded { _ in
            // A quick tap leaves it on.
            if ear.talking || talk == nil && since.map({ $0.timeIntervalSinceNow < -0.6 }) == true { stop() } else { ear.type() }
            since = nil
        })
        // Something else took over the screen, e.g. a call, so it isn't sent.
        .onChange(of: down) { _, d in if !d, since != nil { ear.cancel(); since = nil } }
        .accessibilityElement().accessibilityLabel(busy ? (ear.talking ? "Send voice message" : "Stop and write it down") : "Type by speaking").accessibilityAddTraits(.isButton)
        .accessibilityAction { if !on { return }; if busy { stop() } else { ear.start(model, full: stop); ear.type() } }
        .accessibilityActions { if talk != nil, on, ear.doing == .nothing { Button("Record a voice message") { ear.start(model, full: stop); ear.talk() } } }
    }
    private func stop() {
        if ear.talking { guard ear.doing == .listening else { return }; Task { if let s = await ear.said(model) { talk?(s) } }; return }
        Task { if let t = await ear.finish(model) { words(t) } }
    }
}
