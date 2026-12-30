import AudioToolbox
import SwiftUI
import UserNotifications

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
    /// Closed earlier with a passphrase set; it has to be typed to go on.
    var waiting = false
    /// Lock on leaving the app, once there's a passphrase. Otherwise it stays open and can buzz.
    var lockOnLeaving = true { didSet { if !lockOnLeaving { UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in } } } }
    var stayAwake = true { didSet { UIApplication.shared.isIdleTimerDisabled = running && stayAwake } }

    @ObservationIgnored private var phone: Phone?
    // One at a time, off the screen's thread; some calls take up to a second.
    @ObservationIgnored private let work = DispatchQueue(label: "murmur", qos: .userInitiated)

    static let nothing = Snapshot(locked: false, triesLeft: 0, canLock: false, near: 0, need: 0, myCode: "", crowd: nil, contacts: [], nearby: [], chat: [], alerts: [], plans: [])

    init() {
        #if DEBUG
        if demo() { return }
        #endif
        if let k = Safe.keep, let left = kept(keep: k) { waiting = true; now.triesLeft = left }
    }

    func start(crowd: String?, need: Int) async {
        guard phone == nil, !starting else { return }
        starting = true
        defer { starting = false }
        let eyes = Eyes(model: self)
        do {
            phone = try await onWork { try Phone.start(crowd: crowd, need: UInt32(need), watcher: eyes, keep: Safe.keep) }
            running = true
            tab = .people
            UIApplication.shared.isIdleTimerDisabled = stayAwake
        } catch { tell(error) }
    }
    /// The passphrase, on the lock screen.
    func unlock(_ pass: String) async {
        let left: UInt32
        if waiting, let k = Safe.keep {
            let eyes = Eyes(model: self)
            guard let got = try? await onWork({ resume(keep: k, pass: pass, watcher: eyes) }) else { return }
            switch got {
            case .open(let p):
                (phone, running, waiting) = (p, true, false)
                UIApplication.shared.isIdleTimerDisabled = stayAwake
                return
            case .wrong(let l): left = l
            case .wiped: return wipe()
            case .failed(let t): return say(t)
            }
            now.triesLeft = left
        } else {
            switch await act({ $0.unlock(pass: pass) }) {
            case .wrong(let l): left = l
            case .wiped: return wipe()
            default: return
            }
        }
        say(left == 1 ? "Wrong. One more wrong try wipes everything." : "Wrong. \(left) tries left.")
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
        guard now.canLock, !now.locked, let phone else { return }
        let locking = lockOnLeaving
        let app = UIApplication.shared
        var ticket = UIBackgroundTaskIdentifier.invalid
        ticket = app.beginBackgroundTask { app.endBackgroundTask(ticket) }
        if locking { now = Model.nothing }
        work.async { if locking { try? phone.lock() } else { phone.save() }; DispatchQueue.main.async { app.endBackgroundTask(ticket) } }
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
    func buzz() {
        later { _ in
            if UIApplication.shared.applicationState == .active { AudioServicesPlayAlertSound(kSystemSoundID_Vibrate); return }
            // Says nothing about what it is: it's readable on a locked phone.
            let c = UNMutableNotificationContent()
            c.body = "Something new"
            c.sound = .default
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "new", content: c, trigger: nil))
        }
    }
    func note(text: String) { later { $0.say(text) } }
}

#if DEBUG
extension Model {
    /// Made-up content for pictures: `-demo chat`. Or the real thing at once: `-autostart yes`.
    func demo() -> Bool {
        let args = UserDefaults.standard
        if args.string(forKey: "autostart") != nil {
            Task { await start(crowd: newCrowdCode(), need: 2); print("murmur core started: \(running)") }
            return true
        }
        guard let show = args.string(forKey: "demo") else { return false }
        let t = UInt64(Date.now.timeIntervalSince1970)
        let code = "K7QJ2MBXW4TN6PZDRC3YHV5LSGAEFUIO2W7XK4MTB6QJNPZR3YDH"
        now = Snapshot(locked: show == "lock", triesLeft: 5, canLock: true, near: 4, need: 3, myCode: code, crowd: "K7QJ-2MBX-W4TN-6PZD",
            contacts: ["Leila", "Omid", "Sara"].map { Contact(code: $0, name: $0, reachable: $0 != "Sara") }, nearby: [code],
            chat: [Line(id: "1", from: "Leila", mine: false, only: nil, text: "Is anyone near the station?", at: t - 300), Line(id: "2", from: "", mine: true, only: nil, text: "Two streets away. It's quiet here.", at: t - 240), Line(id: "3", from: "Omid", mine: false, only: nil, text: "Don't take the bridge, it's packed.", at: t - 60)],
            alerts: [Alert(id: "a", danger: .police, square: squareAt(lat: 35.6892, lon: 51.389, east: 0, north: 2), sure: true, text: "two vans by the fountain", from: "Leila", at: t - 120, backed: true),
                     Alert(id: "b", danger: .gas, square: squareAt(lat: 35.6892, lon: 51.389, east: 2, north: 0), sure: false, text: "", from: "Omid", at: t - 30, backed: false)],
            plans: [Plan(id: "p", what: "Silent vigil", area: "old bazaar", starts: t + 5400, opens: t + 3600, spot: nil, sure: true, from: "Omid", backed: true, holding: true, at: t - 150),
                    Plan(id: "q", what: "March downtown", area: "river side", starts: t + 90000, opens: t + 88200, spot: nil, sure: false, from: "Someone you haven't met", backed: false, holding: false, at: t - 20)])
        tab = show == "newplan" ? .plans : ["scan", "mycode"].contains(show) ? .people : Tab(rawValue: show) ?? .around
        running = true
        return true
    }
}
#endif
