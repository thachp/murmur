import AudioToolbox
import SwiftUI
import UserNotifications

/// Holds what the core last said, and passes on what the person does.
@MainActor @Observable
final class Model {
    var now = Model.nothing { didSet { badge() } }
    var running = false
    var starting = false
    var tab = Tab.around
    /// Photos on pins, once they're here.
    var pinShots: [String: UIImage] = [:]
    /// The pin whose page is open.
    var pinOpen: String?
    /// Strangers' messages, only for those who ask for them. Warnings come in either way.
    var publicOn = UserDefaults.standard.bool(forKey: "publicOn") { didSet { UserDefaults.standard.set(publicOn, forKey: "publicOn") } }
    /// Came in to chat with people nearby, so chat begins in public, if that's on.
    var nearby = false
    var note: String?
    /// The bottom bar makes room for the keyboard.
    var typing = false
    /// Closed earlier with a passphrase set; it has to be typed to go on.
    var waiting = false
    /// Closed earlier in everyday mode, and coming back by itself.
    var opening = false
    /// The lock is Face ID or the phone's passcode, not a passphrase. Only means something once there's a lock.
    var phoneLocked = Safe.hasKey
    /// Lock on leaving the app, once there's a passphrase. Otherwise it stays open and can buzz.
    var lockOnLeaving = true { didSet { if !lockOnLeaving { UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in } } } }
    /// Puts the wipe button on every screen. Remembered, or it would be gone just when the phone has closed Crowdhum.
    var highRisk = UserDefaults.standard.bool(forKey: "highRisk") {
        didSet {
            UserDefaults.standard.set(highRisk, forKey: "highRisk")
            badge()
            // Everyday mode keeps people without a lock. Here that's erased at once.
            let on = !highRisk
            Task { await act { $0.remember(on: on) } }
            // The same signals in several crowds would give away that it's one phone.
            if highRisk, !now.staying.isEmpty { Task { await act { try $0.stayWithNobody() } } }
            if highRisk, now.crowds.count > 1 { Task { await act { try $0.onlyHere() } } }
            say(highRisk ? "High-risk mode. Hold the red button for a second to erase everything." + (now.canLock && phoneLocked ? " Someone could make you unlock with your face, so set a passphrase in Settings." : "") + (now.canLock ? "" : " Without a lock, Crowdhum now forgets everyone when it closes.") : "Everyday mode. Erasing everything is in Settings now.")
        }
    }
    /// Say so when someone we've met writes. Never in high-risk mode, where a buzz should only mean danger.
    var messageAlerts = UserDefaults.standard.object(forKey: "messageAlerts") == nil || UserDefaults.standard.bool(forKey: "messageAlerts") { didSet { UserDefaults.standard.set(messageAlerts, forKey: "messageAlerts"); badge() } }
    /// A notice was tapped.
    static weak var shown: Model?
    /// Without this, nothing can be heard from a phone in a pocket, not even a warning. The phone asks only once.
    private func askToAlert() { UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in } }
    /// The number on the app's icon: messages we haven't read, from people we've met.
    @ObservationIgnored private var badged = -1
    private func badge() {
        let n = messageAlerts && !highRisk ? Int(now.unreadCount) : 0
        // Coming back up, nothing has been counted yet.
        guard n != badged, running else { return }
        badged = n
        UNUserNotificationCenter.current().setBadgeCount(n)
    }
    /// Get the street map here without being asked.
    /// Has held the map once, so no more tips about it.
    var heldMap = UserDefaults.standard.bool(forKey: "heldMap") { didSet { UserDefaults.standard.set(heldMap, forKey: "heldMap") } }
    var saveMaps = UserDefaults.standard.object(forKey: "saveMaps") == nil || UserDefaults.standard.bool(forKey: "saveMaps") { didSet { UserDefaults.standard.set(saveMaps, forKey: "saveMaps") } }
    /// It tells a server roughly where we are, so never in high-risk mode, nor while becoming someone new.
    var savesMaps: Bool { saveMaps && !highRisk && now.quiet == nil }
    /// How it works has been shown. Not a secret, and gone after a wipe.
    /// To the rules. A screenshot run only asks when told to.
    var agreed = UserDefaults.standard.bool(forKey: "agreed") || Model.posing { didSet { UserDefaults.standard.set(agreed, forKey: "agreed") } }
    private static var posing: Bool {
        #if DEBUG
        UserDefaults.standard.string(forKey: "demo") != nil && UserDefaults.standard.object(forKey: "agreed") == nil
        #else
        false
        #endif
    }
    var introduced = UserDefaults.standard.bool(forKey: "introduced") { didSet { UserDefaults.standard.set(introduced, forKey: "introduced") } }
    var stayAwake = true { didSet { UIApplication.shared.isIdleTimerDisabled = running && stayAwake } }

    @ObservationIgnored private var seen: Set<String> = []
    /// True once for each fresh warning, and once more when it's confirmed.
    func unseen(_ a: Alert) -> Bool { Date.now.timeIntervalSince1970 - Double(a.at) < 300 && seen.insert("\(a.id)\(a.sure)").inserted }

    /// To tell whether a danger is close.
    @ObservationIgnored weak var position: Position?
    @ObservationIgnored private var phone: Phone?
    /// Trying it alone, with pretend friends. Nobody else is reached, and nothing is kept.
    private(set) var trial: Trial?
    @ObservationIgnored private var before = (publicOn: false, highRisk: false)
    // One at a time, off the screen's thread; some calls take up to a second.
    @ObservationIgnored private let work = DispatchQueue(label: "murmur", qos: .userInitiated)

    static let nothing = Snapshot(locked: false, triesLeft: 0, canLock: false, near: 0, need: 0, quiet: nil, myCode: "", myName: "", crowd: nil, crowdName: "", crowds: [], contacts: [], nearby: [], asking: [], touching: [], together: nil, seeking: nil, sought: [], chat: [], posts: [], alerts: [], plans: [], unread: [], unreadCount: 0, parked: nil)

    init() {
        sweepFilms()
        Model.shown = self
        #if DEBUG
        if demo() { return }
        #endif
        guard let k = Safe.keep else { return }
        if let left = kept(keep: k) { waiting = true; now.triesLeft = left }
        // Only there if Crowdhum was closed in the middle of switching.
        else if highRisk { forget(keep: k) }
        else if remembered(keep: k) { opening = true; Task { await comeUp(k) } }
    }
    private func comeUp(_ k: Keep) async {
        let eyes = Eyes(model: self)
        let got = try? await onWork { reopen(keep: k, watcher: eyes, antenna: nil) }
        switch got {
        case .open(let p):
            (phone, running) = (p, true)
            UIApplication.shared.isIdleTimerDisabled = stayAwake
            askToAlert()
        case .failed(let t): say(t)
        default: break
        }
        opening = false
    }

    func start(crowd: String?, name: String = "", need: Int) async {
        guard phone == nil, !starting else { return }
        starting = true
        defer { starting = false }
        let eyes = Eyes(model: self)
        do {
            let keeps = !highRisk
            phone = try await onWork {
                let p = try Phone.start(crowd: crowd, need: UInt32(need), watcher: eyes, keep: Safe.keep, antenna: nil)
                p.remember(on: keeps)
                if !name.isEmpty { try? p.nameCrowd(name: name) }
                return p
            }
            nearby = crowd == nil && !highRisk
            running = true
            tab = nearby ? .chat : .people
            askToAlert()
            UIApplication.shared.isIdleTimerDisabled = stayAwake
        } catch { tell(error) }
    }
    func tryAlone() async {
        guard phone == nil, !starting else { return }
        starting = true
        defer { starting = false }
        let eyes = Eyes(model: self)
        do {
            let t = try await onWork { try Trial.start(watcher: eyes) }
            before = (publicOn, highRisk)
            (trial, phone, nearby, running, tab) = (t, t.phone(), false, true, .chat)
            UIApplication.shared.isIdleTimerDisabled = stayAwake
        } catch { tell(error) }
    }
    /// Back to the start, as if it never happened.
    func endTrial() async {
        guard let t = trial else { return }
        try? await onWork { t.end() }
        guard trial != nil else { return }
        (trial, phone, running, now, pinOpen, pinShots, seen) = (nil, nil, false, Model.nothing, nil, [:], [])
        // There was no lock yet, or there'd be a real crowd to open.
        Safe.dropKey()
        phoneLocked = false
        (publicOn, highRisk) = before
        note = nil
        UIApplication.shared.isIdleTimerDisabled = false
        UNUserNotificationCenter.current().removeAllDeliveredNotifications()
        UNUserNotificationCenter.current().removeAllPendingNotificationRequests()
    }
    /// Lock with Face ID or the phone's passcode, in place of any passphrase.
    func lockWithPhone() async {
        guard let key = await Safe.newKey() else { return say("Nothing changed. Crowdhum couldn't use your phone's lock.") }
        guard await act({ try $0.setPassphrase(pass: key) }) != nil else { return Safe.dropKey() }
        phoneLocked = true
        say("Done. Crowdhum opens with \(Safe.phoneLock ?? "your passcode") now.")
    }
    /// Lock with a passphrase, in place of the phone's lock.
    func lock(with pass: String) async -> Bool {
        guard await act({ try $0.setPassphrase(pass: pass) }) != nil else { return false }
        Safe.dropKey()
        phoneLocked = false
        return true
    }
    func unlockWithPhone() async {
        switch await Safe.key("Unlock Crowdhum") {
        case .no: return
        case .gone: say("Your phone's passcode was turned off, so what was saved can't be opened. Wipe to start over.")
        case .key(let k):
            // Closed halfway through changing the lock: the passphrase is still the one.
            if await unlock(k) { Safe.dropKey(); phoneLocked = false }
        }
    }
    /// The passphrase, on the lock screen. True if it was wrong.
    @discardableResult func unlock(_ pass: String) async -> Bool {
        let left: UInt32
        if waiting, let k = Safe.keep {
            let eyes = Eyes(model: self)
            guard let got = try? await onWork({ resume(keep: k, pass: pass, watcher: eyes, antenna: nil) }) else { return false }
            switch got {
            case .open(let p):
                (phone, running, waiting) = (p, true, false)
                UIApplication.shared.isIdleTimerDisabled = stayAwake
                return false
            case .wrong(let l): left = l
            case .wiped: wipe(); return false
            case .failed(let t): say(t); return false
            }
            now.triesLeft = left
        } else {
            switch await act({ $0.unlock(pass: pass) }) {
            case .wrong(let l): left = l
            case .wiped: wipe(); return false
            default: return false
            }
        }
        say(left == 1 ? "Wrong. One more wrong try wipes everything." : "Wrong. \(left) tries left.")
        return true
    }

    /// `from`: a person's code, or empty for what was said to everyone.
    func read(_ from: String) async {
        #if DEBUG
        if phone == nil { now.unread.removeAll { $0 == from }; return }
        #endif
        await act { try $0.read(from: from.isEmpty ? nil : from) }
    }
    /// The photo in this message, once all of it is here.
    func photo(_ id: String) async -> Data? {
        #if DEBUG
        // A recording, packed as if it came from the microphone. Also left next to it, for the core to check.
        if phone == nil, id == "talk", let f = UserDefaults.standard.string(forKey: "talk") {
            let d = (try? Data(contentsOf: URL(filePath: f))).flatMap { pack(Data($0.dropFirst(78))) }?.file
            try? d?.write(to: URL(filePath: f + ".m4a"))
            return d
        }
        if phone == nil, id == "film" { return UserDefaults.standard.string(forKey: "film").flatMap { try? Data(contentsOf: URL(filePath: $0)) } }
        if phone == nil { return Model.sunset }
        #endif
        return await act { try $0.photo(id: id) } ?? nil
    }
    func pinPhoto(_ id: String) async -> Data? {
        #if DEBUG
        if phone == nil { return Model.sunset }
        #endif
        return await act { try $0.pinPhoto(id: id) } ?? nil
    }
    /// The photo of where we parked.
    func parkedPhoto() async -> Data? {
        #if DEBUG
        if phone == nil { return Model.sunset }
        #endif
        return await act { try $0.parkedPhoto() } ?? nil
    }
    /// One more crowd, and on to it. In high-risk mode, in place of the one we're in. False if it didn't work.
    /// nil: the open one.
    func join(_ crowd: String?, name: String = "") async -> Bool {
        #if DEBUG
        if phone == nil { return true }
        #endif
        let alone = highRisk
        nearby = false
        return await act { (p: Phone) -> Bool in
            if alone { try p.moveTo(crowd: crowd); if !name.isEmpty { try p.nameCrowd(name: name) } } else { try p.joinCrowd(crowd: crowd, name: name) }
            return true
        } != nil
    }
    /// Look at another crowd we're in. Everything we send goes there from then on.
    /// `person`: open the chat with them.
    func show(_ c: Joined, person: String? = nil) async {
        // First, as the chat starts afresh the moment the crowd changes.
        (nearby, calling) = (c.code == nil && c.unread == 0 && person == nil && !highRisk, person)
        #if DEBUG
        if phone == nil { for i in now.crowds.indices { now.crowds[i].here = now.crowds[i].id == c.id }; (now.crowd, now.crowdName) = (c.code, c.name); return }
        #endif
        await act { try $0.showCrowd(id: c.id) }
    }
    /// Whose chat to open once the crowd has changed.
    @ObservationIgnored var calling: String?
    /// Open the chat with them, in the crowd where they are now.
    func write(_ c: Contact) async {
        if let there = now.crowds.first(where: { $0.id == c.elsewhere }) { await show(there, person: c.code) } else { calling = c.code }
        tab = .chat
    }
    /// The crowd on screen.
    var here: Joined? { now.crowds.first { $0.here } }
    func leave(_ c: Joined) async {
        let last = now.crowds.count < 2
        nearby = last
        guard await act({ try $0.leaveCrowd(id: c.id) }) != nil else { nearby = false; return }
        say(last ? "You're back with people nearby." : "You've left \(c.name).")
    }
    /// Why someone can't be written to right now.
    /// Joining and leaving a crowd, asked for from the menu on any screen.
    var moving = false
    var leaving = false
    func another() { if now.crowds.count < 3 { moving = true } else { say("You can be in three crowds at once. Leave one first.") } }
    /// The one we stay together with, or asked to.
    func staying(_ c: Contact) -> Staying? { highRisk ? nil : now.staying.first { $0.code == c.code && ($0.agreed || $0.mine) } }
    @ObservationIgnored private var planned: [String: UInt64]?
    /// An iPhone may put us to sleep once nobody is connected, so the alert is planned ahead, and put off at every sign of life.
    func planAlerts() {
        let center = UNUserNotificationCenter.current()
        if planned == nil {
            // From before the app was closed. Nobody's watching over those any more.
            center.getPendingNotificationRequests { all in center.removePendingNotificationRequests(withIdentifiers: all.map(\.identifier).filter { $0.hasPrefix("lost ") }) }
            planned = [:]
        }
        var new: [String: UInt64] = [:]
        for s in highRisk ? [] : now.staying { if let t = s.alert { new[s.code] = t } }
        guard new != planned else { return }
        for s in now.staying { if let t = new[s.code], planned?[s.code] != t {
            let c = UNMutableNotificationContent()
            c.body = "You may have lost \(s.name)"
            c.sound = .default
            center.add(UNNotificationRequest(identifier: "lost \(s.code)", content: c, trigger: UNTimeIntervalNotificationTrigger(timeInterval: max(1, Double(t) - Date.now.timeIntervalSince1970), repeats: false)))
        } }
        let over = (planned ?? [:]).keys.filter { new[$0] == nil }
        // Just lost: that one is going off right now.
        center.removePendingNotificationRequests(withIdentifiers: over.filter { c in !now.staying.contains { $0.code == c && $0.lost } }.map { "lost \($0)" })
        planned = new
    }
    func away(_ c: Contact) -> String { now.crowds.first { $0.id == c.elsewhere }.map { "In \($0.name)" } ?? "Can't reach them now" }
    /// Off this phone only. It comes back if it's confirmed later.
    func clear(_ a: Alert) async {
        #if DEBUG
        if phone == nil { withAnimation { now.alerts.removeAll { $0.id == a.id } }; return }
        #endif
        await act { try $0.clear(id: a.id) }
    }
    /// The same, but it stays away once it's confirmed too.
    func hide(_ a: Alert) async {
        #if DEBUG
        if phone == nil { return await clear(a) }
        #endif
        await act { try $0.hideWarning(id: a.id) }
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

    /// Become someone new. `quiet`: off the air for about 20 minutes first.
    func burn(quiet: Bool) async {
        guard let told = await act({ try $0.burn(quiet: quiet) }) else { return }
        say(told == 0 ? "You're someone new. Nobody was near to be told." : "You're someone new. The people near you are told to stop trusting the old you.")
        guard quiet else { return }
        // With Bluetooth off, iPhones pause the app, so it can only come back once opened.
        let center = UNUserNotificationCenter.current()
        guard (try? await center.requestAuthorization(options: [.alert, .sound])) == true else { return }
        // The core tells us when a moment later.
        for _ in 0..<20 where now.quiet == nil { try? await Task.sleep(for: .milliseconds(100)) }
        guard let until = now.quiet else { return }
        let c = UNMutableNotificationContent()
        c.body = "Open to continue"
        c.sound = .default
        let wait = max(1, Double(until) - Date.now.timeIntervalSince1970)
        try? await center.add(UNNotificationRequest(identifier: "back", content: c, trigger: UNTimeIntervalNotificationTrigger(timeInterval: wait, repeats: false)))
    }
    func comeBack() async {
        UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: ["back"])
        await act { try $0.comeBack() }
    }

    @ObservationIgnored private var away = false
    func returned() {
        UNUserNotificationCenter.current().removeAllDeliveredNotifications()
        guard away else { return }
        away = false
        Task { await act { $0.resumed() } }
    }
    func left() {
        away = true
        guard !now.locked, let phone else { return }
        let locking = now.canLock && lockOnLeaving
        let app = UIApplication.shared
        var ticket = UIBackgroundTaskIdentifier.invalid
        ticket = app.beginBackgroundTask { app.endBackgroundTask(ticket) }
        if locking { now = Model.nothing }
        work.async { if locking { try? phone.lock() } else { phone.save() }; DispatchQueue.main.async { app.endBackgroundTask(ticket) } }
    }
    /// Erase everything and close. Ending the app also clears what the screens held in memory.
    func wipe() {
        if trial != nil { Task { await endTrial(); say("The demo is over. In your own crowd, this erases everything and closes Crowdhum.") }; return }
        now = Model.nothing
        UNUserNotificationCenter.current().removeAllDeliveredNotifications()
        UNUserNotificationCenter.current().setBadgeCount(0)
        UserDefaults.standard.removeObject(forKey: "highRisk")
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
    func changed(now: Snapshot) { later { $0.now = now; $0.planAlerts() } }
    /// Three for danger, two when a meeting place opens, one for anything else.
    func buzz(why: Buzz, crowd: String?) {
        later { m in
            if let crowd, UIApplication.shared.applicationState == .active { if case .danger = why { m.say("Warning in \(crowd)") } else { m.say("Something new in \(crowd)") } }
            var times = switch why { case .danger: 3; case .placeOpen: 2; case .news: 1 }
            // Far away, it's worth knowing but no reason to jump.
            if case .danger(let at) = why, let here = m.position?.here, away(square: at, lat: here.latitude, lon: here.longitude).map({ $0.meters > 1500 }) ?? false { times = 1 }
            if UIApplication.shared.applicationState == .active {
                for i in 0..<times { DispatchQueue.main.asyncAfter(deadline: .now() + 0.7 * Double(i)) { AudioServicesPlayAlertSound(kSystemSoundID_Vibrate) } }
                return
            }
            // Says nothing about what it is: it's readable on a locked phone.
            // iPhones don't let apps shape a buzz in the background, so it's one notice per buzz.
            let center = UNUserNotificationCenter.current()
            for i in 0..<times {
                let c = UNMutableNotificationContent()
                c.body = "Something new"
                c.sound = .default
                center.add(UNNotificationRequest(identifier: "new\(i)", content: c, trigger: i == 0 ? nil : UNTimeIntervalNotificationTrigger(timeInterval: 1.5 * Double(i), repeats: false)))
            }
            // One in the list is enough.
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5 * Double(times)) { center.removeDeliveredNotifications(withIdentifiers: (0..<max(0, times - 1)).map { "new\($0)" }) }
        }
    }
    /// One soft buzz, and who it's from. Not what they wrote: it's readable on a locked phone.
    func message(from: String, code: String, crowd: String?) {
        later { m in
            guard m.messageAlerts, !m.highRisk else { return }
            let text = "New message from \(from)" + (crowd.map { " in \($0)" } ?? "")
            if UIApplication.shared.applicationState == .active {
                // Looking at that chat already: then it's read within a moment.
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) {
                    guard crowd != nil || m.now.unread.contains(code) else { return }
                    UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                    m.say(text)
                }
                return
            }
            let c = UNMutableNotificationContent()
            c.body = text
            c.sound = .default
            // The newest from each person takes the place of the one before.
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "message \(from.hashValue)", content: c, trigger: nil))
        }
    }
    /// Someone waits for an answer, so a full buzz, and not only for those who want message alerts.
    func sought(from: String) {
        later { m in
            guard !m.highRisk else { return }
            if UIApplication.shared.applicationState == .active { return AudioServicesPlayAlertSound(kSystemSoundID_Vibrate) }
            let c = UNMutableNotificationContent()
            c.body = "\(from) is looking for you"
            c.sound = .default
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "sought", content: c, trigger: nil))
        }
    }
    /// Like `sought`.
    func stays(from: String) {
        later { m in
            guard !m.highRisk else { return }
            if UIApplication.shared.applicationState == .active { return AudioServicesPlayAlertSound(kSystemSoundID_Vibrate) }
            let c = UNMutableNotificationContent()
            c.body = "\(from) wants to stay together"
            c.sound = .default
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "stays", content: c, trigger: nil))
        }
    }
    /// With the app closed, the alert was planned already. See `planAlerts`.
    func lost(who: String) {
        later { m in
            guard !m.highRisk, UIApplication.shared.applicationState == .active else { return }
            for i in 0..<2 { DispatchQueue.main.asyncAfter(deadline: .now() + 0.7 * Double(i)) { AudioServicesPlayAlertSound(kSystemSoundID_Vibrate) } }
        }
    }
    func note(text: String) { later { $0.say(text) } }
}

#if DEBUG
extension Model {
    static var sunset: Data? {
        UIGraphicsImageRenderer(size: CGSize(width: 640, height: 440)).image { c in
            let g = CGGradient(colorsSpace: nil, colors: [UIColor.systemIndigo.cgColor, UIColor.systemOrange.cgColor] as CFArray, locations: nil)!
            c.cgContext.drawLinearGradient(g, start: .zero, end: CGPoint(x: 0, y: 440), options: [])
            UIColor.systemYellow.setFill(); c.cgContext.fillEllipse(in: CGRect(x: 260, y: 230, width: 120, height: 120))
            for (ink, points) in [(UIColor(red: 0.36, green: 0.22, blue: 0.45, alpha: 1), [(0, 340), (130, 250), (230, 320), (380, 290), (500, 230), (640, 330)]), (UIColor(red: 0.13, green: 0.1, blue: 0.22, alpha: 1), [(0, 370), (180, 330), (330, 390), (480, 345), (640, 380)])] {
                let hill = UIBezierPath(); hill.move(to: CGPoint(x: 0, y: 440)); for p in points { hill.addLine(to: CGPoint(x: p.0, y: p.1)) }; hill.addLine(to: CGPoint(x: 640, y: 440)); hill.close(); ink.setFill(); hill.fill()
            }
        }.jpegData(compressionQuality: 0.6)
    }
    /// Made-up content for pictures: `-demo chat`. Or the real thing at once: `-autostart yes`.
    func demo() -> Bool {
        let args = UserDefaults.standard
        if args.string(forKey: "autostart") != nil {
            if let f = args.string(forKey: "speech") { Task.detached { Ear.tryVoice(f) } }
            Task { await start(crowd: newCrowdCode(), need: 2); print("Crowdhum core started: \(running)") }
            return true
        }
        guard let show = args.string(forKey: "demo") else { return false }
        let t = UInt64(Date.now.timeIntervalSince1970)
        let code = "K7QJ2MBXW4TN6PZDRC3YHV5LSGAEFUIO2W7XK4MTB6QJNPZR3YDH"
        now = Snapshot(locked: show == "lock", triesLeft: 5, canLock: show != "met", near: show == "quiet" ? 0 : 4, need: 3, quiet: show == "quiet" ? t + 1140 : nil, myCode: code, myName: "Patrick", crowd: show == "nearby" ? nil : "K7QJ-2MBX-W4TN-6PZD", crowdName: "Family", crowds: ["crowds", "crowdmenu"].contains(show) ? [Joined(id: 1, name: "People nearby", code: nil, near: 6, unread: 3, danger: true, here: false), Joined(id: 2, name: "Family", code: "K7QJ-2MBX-W4TN-6PZD", near: 4, unread: 1, danger: false, here: true), Joined(id: 3, name: "Hiking club", code: "W4TN-6PZD-K7QJ-2MBX", near: 2, unread: 0, danger: false, here: false)] : [],
            contacts: (show == "alone" ? [] : ["Leila", "Omid", "Sara"]).map { Contact(code: $0, name: $0, reachable: $0 != "Sara", elsewhere: show == "crowds" && $0 == "Sara" ? 1 : nil, colour: ["Leila": 0, "Omid": 4][$0] ?? 6, look: "") }, nearby: [code], asking: show == "asked" ? [Asking(code: "z", name: "Liz", touched: false)] : [], touching: show == "same" ? [Touching(id: 1, pictures: ["🐘", "🍋", "🚲"], waiting: false)] : [], together: nil, seeking: show == "finding" ? Seeking(code: "Leila", name: "Leila", agreed: true, level: 3, trend: 1) : show == "arrow" ? Seeking(code: "Leila", name: "Leila", agreed: true, level: 1, trend: 0, place: Place(lat: 35.6899, lon: 51.3899), placed: t, off: 8) : show == "asking" ? Seeking(code: "Leila", name: "Leila", agreed: true, level: nil, trend: 0) : nil, sought: ["sought", "agreed"].contains(show) ? [Sought(code: "Leila", name: "Leila", agreed: show == "agreed")] : [],
            chat: [Line(id: "1", from: "Leila", mine: false, only: nil, text: "Is anyone near the #station?", at: t - 300, re: nil, photo: nil, got: 0), Line(id: "2", from: "", mine: true, only: nil, text: "Two streets from the #station. It's quiet here.", at: t - 240, re: nil, photo: nil, got: 2, reacts: [Reaction(face: "👍", count: 2, mine: false, who: ["Leila", "Omid"]), Reaction(face: "❤️", count: 1, mine: false, who: ["Sara"])]), Line(id: "3", from: "Omid", mine: false, only: nil, text: "Don't take the bridge, it's packed.", at: t - 60, re: nil, photo: nil, got: 0, reacts: [Reaction(face: "😮", count: 2, mine: true, who: ["Sara"])]), Line(id: "7", from: "Leila", mine: false, only: nil, text: "", at: t - 20, re: nil, photo: Photo(have: 15, of: 15, sending: 0, lost: false), got: 0), Line(id: "8", from: "Omid", mine: false, only: "Omid", text: "", at: t - 15, re: nil, photo: Photo(have: 6, of: 15, sending: 0, lost: false), got: 0)],
            posts: [Line(id: "4", from: "Guest K7QJ", mine: false, only: nil, text: "Best spot for the #fireworks?", at: t - 400, re: nil, photo: nil, got: 0), Line(id: "5", from: "Guest WX4T", mine: false, only: nil, text: "By the clock tower. There's #food there too.", at: t - 340, re: nil, photo: nil, got: 0, reacts: [Reaction(face: "👍", count: 12, mine: true, who: [])]), Line(id: "6", from: "", mine: true, only: nil, text: "Thanks! Heading there for the #fireworks.", at: t - 200, re: Quote(from: "Guest WX4T", mine: false, text: "By the clock tower. There's #food there too."), photo: nil, got: 2)],
            alerts: [Alert(id: "a", danger: .police, square: squareAt(lat: 35.6892, lon: 51.389, east: 0, north: 2), sure: true, text: "two vans by the fountain", from: "Leila", at: t - 120, backed: true),
                     Alert(id: "c", danger: .safe, square: squareAt(lat: 35.6892, lon: 51.389, east: -2, north: -1), sure: true, text: "metro gate open", from: "Sara", at: t - 90, backed: true),
                     Alert(id: "h", danger: .help, square: squareAt(lat: 35.6892, lon: 51.389, east: 1, north: -1), sure: false, text: "", from: "Leila", at: t - 20, backed: false),
                     Alert(id: "b", danger: .gas, square: squareAt(lat: 35.6892, lon: 51.389, east: 2, north: 0), sure: false, text: "", from: "Omid", at: t - 30, backed: false)],
            plans: [Plan(id: "p", what: "Silent vigil", area: "old bazaar", starts: t + 5400, opens: t + 3600, spot: nil, sure: true, from: "Omid", backed: true, holding: true, trouble: nil, at: t - 150, reacts: [Reaction(face: "👍", count: 3, mine: true, who: ["Leila", "Sara"]), Reaction(face: "❤️", count: 1, mine: false, who: ["Omid"])]),
                    Plan(id: "q", what: "March downtown", area: "river side", starts: t + 90000, opens: t + 88200, spot: nil, sure: false, from: "Someone you haven't met", backed: false, holding: false, trouble: "The organizer gave you a useless piece of the key. The place may never open, and it may be a trick. Warn the others.", at: t - 20)], unread: ["Omid"], unreadCount: 0, parked: ["parked", "car", "menu"].contains(show) ? Parked(place: Place(lat: 35.6905, lon: 51.3878), note: "Level 3, row C12", at: t - 5400, photo: true) : nil)
        if show == "streetsquiet" { now.alerts = [] }
        func pin(_ id: String, _ text: String, _ east: Int32, _ north: Int32, _ photo: Bool, _ ago: UInt64, mine: Bool = false, met: String? = nil) -> Pin { Pin(id: id, from: mine ? "" : met ?? "Guest K7QJ", mine: mine, text: text, square: squareAt(lat: 35.6892, lon: 51.389, east: east, north: north)!, at: t - ago, photo: photo ? Photo(have: 5, of: 5, sending: 0, lost: false, video: false) : nil, met: met != nil) }
        now.pins = [pin("x", "Best peaches, $4", 2, 3, true, 240, met: "Sara"), pin("y", "Live music by the fountain", -2, 2, false, 900), pin("z", "Tiny book shop, go inside", -2, 2, true, 1800), pin("w", "Fresh bread until 5", -1, -3, false, 2400, mine: true, met: "")]
        now.pins[0].reacts = [Reaction(face: "👍", count: 2, mine: true, who: ["Omid"]), Reaction(face: "❤️", count: 1, mine: false, who: ["Leila"])]
        now.pins[0].notes = [Note(id: "n1", from: "Omid", mine: false, text: "Are there any left?", at: t - 180), Note(id: "n2", from: "", mine: true, text: "I just got some, about ten boxes left", at: t - 120), Note(id: "n3", from: "Leila", mine: false, text: "On my way!", at: t - 30)]
        now.pins[1].notes = [Note(id: "n4", from: "Guest 4TXA", mine: false, text: "They play until 6", at: t - 300)]
        if show.hasPrefix("streetspin:") { let id = String(show.dropFirst(11)); Task { try? await Task.sleep(for: .seconds(1)); pinOpen = id } }
        if show == "pinline" { (now.alerts, now.plans) = ([], []); now.newPin = true }
        if show == "chatlong" {
            now.chat = []
            for i in 0..<150 {
                let mine = i % 3 == 0, words = String(repeating: "word ", count: 1 + i % 23)
                now.chat.append(Line(id: "b\(i)", from: mine ? "" : "Leila", mine: mine, only: nil, text: words + String(i), at: t - 9000 + UInt64(i) * 50, re: nil, photo: nil, got: 0))
            }
        }
        if show == "alone" { (now.chat, now.alerts, now.plans) = ([], [], []) }
        tab = show == "newplan" ? .plans : ["scan", "mycode", "met", "look"].contains(show) ? .people : ["public", "live", "nearby", "crowds", "pinline", "chatlong", "alone", "talk"].contains(show) ? .chat : Tab(rawValue: show) ?? .around
        if show == "film" {
            tab = .chat
            now.chat = [Line(id: "1", from: "Leila", mine: false, only: nil, text: "How's the crowd by the stage?", at: t - 90, re: nil, photo: nil, got: 0), Line(id: "film", from: "", mine: true, only: nil, text: "", at: t - 60, re: nil, photo: Photo(have: 38, of: 38, sending: 0, lost: false, video: true), got: 2), Line(id: "f2", from: "Omid", mine: false, only: nil, text: "", at: t - 10, re: nil, photo: Photo(have: 14, of: 37, sending: 0, lost: false, video: true), got: 0)]
        }
        if show == "talk" {
            tab = .chat
            now.chat = [Line(id: "1", from: "Leila", mine: false, only: nil, text: "Where did you all go?", at: t - 90, re: nil, photo: nil, got: 0), Line(id: "talk", from: "", mine: true, only: nil, text: "", at: t - 60, re: nil, photo: Photo(have: 15, of: 15, sending: 0, lost: false, talk: 11), got: 2), Line(id: "t2", from: "Omid", mine: false, only: nil, text: "", at: t - 30, re: Quote(from: "", mine: true, text: "Voice message"), photo: Photo(have: 9, of: 9, sending: 0, lost: false, talk: 6), got: 0), Line(id: "t3", from: "Sara", mine: false, only: nil, text: "", at: t - 10, re: nil, photo: Photo(have: 5, of: 17, sending: 0, lost: false, talk: 14), got: 0)]
        }
        if show == "meet" { tab = .chat; now.chat.append(Line(id: "9", from: "Leila", mine: false, only: nil, text: "Meet back here.", at: t - 5, re: nil, photo: nil, got: 0, place: Place(lat: 35.6905, lon: 51.3878), meet: true)) }
        if show == "shared" { tab = .chat; now.chat.append(Line(id: "9", from: "Leila", mine: false, only: nil, text: "I parked here: Level 3, row C12", at: t - 5, re: nil, photo: nil, got: 0, place: Place(lat: 35.6905, lon: 51.3878))) }
        if show == "stays" { now.staying = [Staying(code: "Leila", name: "Leila", agreed: false, mine: false, lost: false, last: nil, alert: nil)] }
        if show == "lost" { now.staying = [Staying(code: "Leila", name: "Leila", agreed: true, mine: true, lost: true, last: t - 300, alert: nil)] }
        if show == "staying" { tab = .people; now.staying = [Staying(code: "Leila", name: "Leila", agreed: true, mine: true, lost: false, last: nil, alert: nil), Staying(code: "Omid", name: "Omid", agreed: false, mine: true, lost: false, last: nil, alert: nil)] }
        if show.hasPrefix("store") { store(show, t) }
        running = true
        // To see things arrive.
        if show == "live" { Task {
            for i in 0..<20 {
                try? await Task.sleep(for: .seconds(4))
                let at = UInt64(Date.now.timeIntervalSince1970)
                now.chat.append(Line(id: "live\(i)", from: i % 2 == 0 ? "Leila" : "", mine: i % 2 == 1, only: nil, text: i % 2 == 0 ? "On my way" : "See you at the #station", at: at, re: nil, photo: nil, got: 0))
                if i % 2 == 1 { now.alerts.append(Alert(id: "live\(i)", danger: .fire, square: squareAt(lat: 35.6892, lon: 51.389, east: -1, north: 1), sure: true, text: "", from: "Omid", at: at, backed: true)) }
            }
        } }
        return true
    }
    /// A day out with friends, for the pictures in the stores: `-demo storechat`.
    private func store(_ show: String, _ t: UInt64) {
        func line(_ id: String, _ from: String, _ text: String, _ ago: UInt64, _ photo: Photo? = nil, _ reacts: [Reaction] = []) -> Line { Line(id: id, from: from, mine: from.isEmpty, only: nil, text: text, at: t - ago, re: nil, photo: photo, got: from.isEmpty ? 3 : 0, reacts: reacts) }
        func at(_ east: Int32, _ north: Int32) -> Square? { squareAt(lat: 47.6212, lon: -122.3510, east: east, north: north) }
        let evening = UInt64(Calendar.current.nextDate(after: .now, matching: DateComponents(hour: 18, minute: 30), matchingPolicy: .nextTime)!.timeIntervalSince1970)
        func plan(_ id: String, _ what: String, _ area: String, _ starts: UInt64, _ from: String, _ backed: Bool, _ reacts: [Reaction] = []) -> Plan { Plan(id: id, what: what, area: area, starts: starts, opens: starts - 1800, spot: nil, sure: backed, from: from, backed: backed, holding: true, trouble: nil, at: t - 400, reacts: reacts) }
        (now.crowdName, now.unread, now.unreadCount) = ("Festival friends", [], 0)
        now.contacts = [("Maya", 0), ("Jonas", 4), ("Priya", 6)].map { Contact(code: $0.0, name: $0.0, reachable: true, elsewhere: nil, colour: $0.1, look: "") }
        now.chat = [line("1", "Maya", "Where did everyone go?", 300), line("2", "", "Left of the stage, by the lemonade stand", 240), line("3", "Jonas", "", 180, Photo(have: 15, of: 15, sending: 0, lost: false)), line("4", "", "", 90, Photo(have: 9, of: 9, sending: 0, lost: false, talk: 6)), line("5", "Priya", "On my way!", 20)]
        now.plans = [plan("p", "Dinner at the food trucks", "north gate", evening, "Priya", true), plan("q", "Watch the sunset", "hill by the fountain", evening + 7200, "Jonas", false)]
        now.alerts = [Alert(id: "a", danger: .blocked, square: at(2, 2), sure: true, text: "gate 2 is closed, use gate 3", from: "Jonas", at: t - 120, backed: true)]
        func pin(_ id: String, _ from: String, _ text: String, _ east: Int32, _ north: Int32, _ photo: Bool) -> Pin { Pin(id: id, from: from, mine: from.isEmpty, text: text, square: at(east, north)!, at: t - 600, photo: photo ? Photo(have: 5, of: 5, sending: 0, lost: false) : nil, met: true) }
        now.pins = [pin("x", "Priya", "Best view of the sunset", -2, 1, true), pin("y", "Maya", "Free water refills", 1, -2, false)]
        if show == "storechat" { (now.alerts, now.pins, now.plans) = ([], [], []) }
        if show == "storearrow" { now.seeking = Seeking(code: "Maya", name: "Maya", agreed: true, level: 1, trend: 0, place: Place(lat: 47.6220, lon: -122.3500), placed: t, off: 8) }
        tab = ["storechat": .chat, "storeplans": .plans, "storepeople": .people][show] ?? .around
    }
}
#endif
