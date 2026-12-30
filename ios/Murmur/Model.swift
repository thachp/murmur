import AudioToolbox
import SwiftUI

/// Holds what the core last said, and passes on what the person does.
@MainActor @Observable
final class Model {
    var now = Model.nothing
    var running = false
    var starting = false
    var tab = Tab.around
    var note: String?
    /// The bottom bar makes room for the keyboard.
    var typing = false
    /// Lock on leaving the app, once there's a passphrase.
    var lockOnLeaving = true
    var stayAwake = true { didSet { UIApplication.shared.isIdleTimerDisabled = running && stayAwake } }

    @ObservationIgnored private var phone: Phone?
    // One at a time, off the screen's thread; some calls take up to a second.
    @ObservationIgnored private let work = DispatchQueue(label: "murmur", qos: .userInitiated)

    static let nothing = Snapshot(locked: false, triesLeft: 0, canLock: false, near: 0, need: 0, myCode: "", crowd: nil, contacts: [], nearby: [], chat: [], alerts: [], plans: [])

    init() {
        #if DEBUG
        demo()
        #endif
    }

    func start(crowd: String?, need: Int) async {
        guard phone == nil, !starting else { return }
        starting = true
        defer { starting = false }
        let eyes = Eyes(model: self)
        do {
            phone = try await onWork { try Phone.start(crowd: crowd, need: UInt32(need), watcher: eyes) }
            running = true
            tab = .people
            UIApplication.shared.isIdleTimerDisabled = stayAwake
        } catch { tell(error) }
    }

    /// Do something with the core. Shows a note and returns nil if it couldn't be done.
    @discardableResult
    func act<T: Sendable>(_ f: @escaping @Sendable (Phone) throws -> T) async -> T? {
        guard let phone else { return nil }
        do { return try await onWork { try f(phone) } } catch { tell(error); return nil }
    }
    private func onWork<T: Sendable>(_ f: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { c in work.async { c.resume(with: Result { try f() }) } }
    }
    func tell(_ error: Error) {
        if case Oops.Say(let text) = error { say(text) } else { say(error.localizedDescription) }
    }
    func say(_ text: String) {
        note = text
        Task { try? await Task.sleep(for: .seconds(6)); if note == text { note = nil } }
    }

    @ObservationIgnored private var away = false
    func returned() {
        guard away else { return }
        away = false
        Task { await act { $0.resumed() } }
    }
    func left() {
        away = true
        guard lockOnLeaving, now.canLock, !now.locked, let phone else { return }
        let app = UIApplication.shared
        var ticket = UIBackgroundTaskIdentifier.invalid
        ticket = app.beginBackgroundTask { app.endBackgroundTask(ticket) }
        now = Model.nothing
        work.async { try? phone.lock(); DispatchQueue.main.async { app.endBackgroundTask(ticket) } }
    }
    /// Erase everything and close. Ending the app also clears what the screens held in memory.
    func wipe() {
        now = Model.nothing
        guard let phone else { Streets.eraseDisk(); exit(0) }
        // In case the core is busy, leave anyway.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { exit(0) }
        DispatchQueue.global(qos: .userInteractive).async { phone.wipe(); Streets.eraseDisk(); exit(0) }
    }
}

/// Called by the core, from its own thread.
private final class Eyes: Watcher, @unchecked Sendable {
    private weak var model: Model?
    @MainActor init(model: Model) { self.model = model }
    private func later(_ f: @escaping @MainActor (Model) -> Void) {
        DispatchQueue.main.async { MainActor.assumeIsolated { if let m = self.model { f(m) } } }
    }
    func changed(now: Snapshot) { later { $0.now = now } }
    func buzz() { AudioServicesPlayAlertSound(kSystemSoundID_Vibrate) }
    func note(text: String) { later { $0.say(text) } }
}

#if DEBUG
extension Model {
    /// Made-up content for pictures: `-demo chat`. Or the real thing at once: `-autostart yes`.
    func demo() {
        let args = UserDefaults.standard
        if args.string(forKey: "autostart") != nil {
            Task { await start(crowd: newCrowdCode(), need: 2); print("murmur core started: \(running)") }
            return
        }
        guard let show = args.string(forKey: "demo") else { return }
        let t = UInt64(Date.now.timeIntervalSince1970)
        let code = "K7QJ2MBXW4TN6PZDRC3YHV5LSGAEFUIO2W7XK4MTB6QJNPZR3YDH"
        now = Snapshot(locked: show == "lock", triesLeft: 5, canLock: true, near: 4, need: 3, myCode: code, crowd: "K7QJ-2MBX-W4TN-6PZD",
            contacts: ["Leila", "Omid", "Sara"].map { Contact(code: $0, name: $0, reachable: $0 != "Sara") }, nearby: [code],
            chat: [Line(id: "1", from: "Leila", mine: false, only: nil, text: "Is anyone near the station?", at: t - 300), Line(id: "2", from: "", mine: true, only: nil, text: "Two streets away. It's quiet here.", at: t - 240), Line(id: "3", from: "Omid", mine: false, only: nil, text: "Don't take the bridge, it's packed.", at: t - 60)],
            alerts: [Alert(id: "a", danger: .police, square: squareAt(lat: 35.6892, lon: 51.389, east: 0, north: 2), sure: true, text: "two vans by the fountain", from: "Leila", at: t - 120, backed: true),
                     Alert(id: "b", danger: .gas, square: squareAt(lat: 35.6892, lon: 51.389, east: 2, north: 0), sure: false, text: "", from: "Omid", at: t - 30, backed: false)],
            plans: [Plan(id: "p", what: "Silent vigil", area: "old bazaar", starts: t + 5400, opens: t + 3600, spot: nil, sure: true, from: "Omid", backed: true, holding: true),
                    Plan(id: "q", what: "March downtown", area: "river side", starts: t + 90000, opens: t + 88200, spot: nil, sure: false, from: "Someone you haven't met", backed: false, holding: false)])
        tab = show == "newplan" ? .plans : ["scan", "mycode"].contains(show) ? .people : Tab(rawValue: show) ?? .around
        running = true
    }
}
#endif
