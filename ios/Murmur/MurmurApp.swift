import SwiftUI
import UserNotifications

@main
struct MurmurApp: App {
    @UIApplicationDelegateAdaptor(Delegate.self) private var delegate
    @State private var model = Model()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Root()
                .environment(model)
                .tint(.sky)
                .foregroundStyle(Color.paper)
                .preferredColorScheme(.dark)
                .onChange(of: phase) { _, now in
                    if now == .background { model.left() }
                    // Coming back passes through .inactive, so remember it in the model.
                    if now == .active { model.returned() }
                }
        }
    }
}

final class Delegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    private var cover: UIWindow?
    /// Hides everything from the app switcher, which keeps a picture of the screen.
    /// A window of its own, so it's also above any open sheet.
    func application(_ app: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(hide), name: UIScene.willDeactivateNotification, object: nil)
        center.addObserver(self, selector: #selector(show), name: UIScene.didActivateNotification, object: nil)
        UNUserNotificationCenter.current().delegate = self
        return true
    }
    /// A notice about a message leads to the chat.
    nonisolated func userNotificationCenter(_ c: UNUserNotificationCenter, didReceive r: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
        let chat = r.notification.request.identifier.hasPrefix("message")
        DispatchQueue.main.async { MainActor.assumeIsolated { if chat { Model.shown?.tab = .chat } } }
        done()
    }
    @objc private func hide(_ n: Notification) {
        guard cover == nil, let scene = n.object as? UIWindowScene else { return }
        let w = UIWindow(windowScene: scene)
        w.windowLevel = .alert + 1
        w.rootViewController = UIHostingController(rootView: Cover())
        w.isHidden = false
        cover = w
    }
    @objc private func show() { cover?.isHidden = true; cover = nil }
    /// Other companies' keyboards can record what is typed.
    func application(_ application: UIApplication, shouldAllowExtensionPointIdentifier id: UIApplication.ExtensionPointIdentifier) -> Bool { id != .keyboard }
}

struct Root: View {
    @Environment(Model.self) private var model
    var body: some View {
        ZStack(alignment: .top) {
            Color.ink.ignoresSafeArea()
            if model.waiting { LockScreen() }
            else if model.opening { Flock().frame(width: 120, height: 120).frame(maxWidth: .infinity, maxHeight: .infinity) }
            else if model.introduced || model.running, !model.agreed { Rules { withAnimation { model.agreed = true } } }
            else if !model.running { Welcome() }
            else if model.now.locked { LockScreen() }
            else { Tabs() }
            if let note = model.note {
                Text(note).font(.subheadline).padding(14).frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.raised, in: .rect(cornerRadius: 14))
                    // Never over the button that wipes, in the corner.
                    .padding(.leading, 12).padding(.trailing, model.highRisk ? 156 : 12)
                    .onTapGesture { model.note = nil }
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.default, value: model.note)
    }
}

struct Cover: View {
    var body: some View { ZStack { Color.ink.ignoresSafeArea(); Flock().frame(width: 120, height: 120) } }
}

private struct Looking: Equatable { let cell: Spot?, on: Bool }

/// Always there, so nobody takes the pretend friends or their warnings for real.
private struct DemoBar: View {
    @Environment(Model.self) private var model
    var body: some View {
        HStack {
            Text("Demo. Everyone here is pretend.").font(.subheadline.bold()).frame(maxWidth: .infinity, alignment: .leading)
            Button("End demo") { Task { await model.endTrial() } }.font(.subheadline.bold()).frame(minHeight: 44)
        }
        .foregroundStyle(Color.onSky).tint(.onSky).padding(.horizontal, 20).background(Color.sky)
    }
}

struct Tabs: View {
    @Environment(Model.self) private var model
    @State private var position = Position()
    @State private var streets = Streets()
    @State private var warning: Spot?
    @State private var menu = false
    @State private var planning = false
    @State private var meeting = false
    @State private var inviting = false
    @State private var choosing = false
    @State private var chosen: String?
    @State private var parking = false
    @State private var sharing: Spot?
    @State private var signaling = UserDefaults.standard.string(forKey: "demo") == "signal"
    @State private var toCar = UserDefaults.standard.string(forKey: "demo") == "car"
    @Environment(\.scenePhase) private var phase
    /// Someone may follow our position now.
    private var followed: Bool { !model.highRisk && model.now.sought.contains { $0.agreed } }
    @Environment(\.accessibilityReduceMotion) private var reduce
    /// The center button has turned into the one that closes its menu.
    @State private var turned = false
    var body: some View {
        @Bindable var model = model
        // The system keeps each screen as it was; only its bar is replaced.
        VStack(spacing: 0) {
        if model.trial != nil { DemoBar() }
        if let until = model.now.quiet { Hushed(until: until) }
        // In high-risk mode nobody gets to follow a signal to us.
        else if !model.highRisk, let s = model.now.sought.first { LookedFor(who: s) }
        else if !model.highRisk, let s = model.now.staying.first(where: { $0.lost || !$0.agreed && !$0.mine }) { StayBar(who: s) }
        if model.now.crowds.count > 1 { CrowdBar() }
        TabView(selection: $model.tab) {
            Around(position: position, warning: $warning, streets: streets).toolbar(.hidden, for: .tabBar).tag(Tab.around)
            // Another crowd is another chat. Nothing half-written comes along to it.
            Chat(position: position).id(model.here?.id ?? 0).toolbar(.hidden, for: .tabBar).tag(Tab.chat)
            Plans().toolbar(.hidden, for: .tabBar).tag(Tab.plans)
            People().toolbar(.hidden, for: .tabBar).tag(Tab.people)
        }
        // Below the screens rather than over them, or it hides what's at their bottom.
        if !model.typing { bar.zIndex(1) }
        }
        .overlay(alignment: .bottom) { if menu { choices } }
        .animation(.snappy(duration: 0.18), value: menu)
        .sheet(isPresented: $planning) { NewPlanSheet() }
        .fullScreenCover(isPresented: $meeting) { Meet() }
        .fullScreenCover(isPresented: Binding { model.now.seeking != nil } set: { _ in }) { if let s = model.now.seeking { Finding(who: s) } }
        .sheet(isPresented: $inviting) { Invite() }
        .sheet(isPresented: $model.moving) { OwnCrowd() }
        .confirmationDialog(leaveText, isPresented: $model.leaving, titleVisibility: .visible) { Button("Leave \(model.now.crowdName)", role: .destructive) { if let c = model.here { Task { await model.leave(c) } } } }
        // Asked only once this sheet is gone, as the next screen can't come up over it.
        .sheet(isPresented: $choosing, onDismiss: { if let c = chosen { chosen = nil; Task { await model.act { try $0.find(code: c) } } } }) { FindWho { chosen = $0 } }
        .fullScreenCover(isPresented: $signaling) { Signals { signaling = false } }
        .fullScreenCover(item: $sharing) { Share(spot: $0, position: position) }
        // From the map or the chat.
        .fullScreenCover(isPresented: .init { model.pinOpen != nil } set: { if !$0 { model.pinOpen = nil } }) { PinPage(id: model.pinOpen ?? "", position: position) }
        .task(id: model.pins.map { "\($0.id) \($0.photo?.have ?? 0)" }) { await model.fillPins() }
        .sheet(isPresented: $parking) { Park(position: position) }
        .fullScreenCover(isPresented: $toCar) { ToCar(position: position) { toCar = false } }
        .onAppear { model.position = position }
        // So the pretend friends can warn about places around here. It stays on this phone.
        .task(id: position.cell) { if let t = model.trial, let h = position.here { t.around(place: Place(lat: h.latitude, lon: h.longitude)) } }
        .onChange(of: followed) { _, on in position.guiding += on ? 1 : -1 }
        // Not from the background, where the phone no longer says when we move.
        .task(id: followed && phase == .active) {
            guard followed, phase == .active else { return }
            while !Task.isCancelled {
                if let h = position.here { let o = position.off; await model.act { try $0.here(place: Place(lat: h.latitude, lon: h.longitude), off: o) } }
                try? await Task.sleep(for: .seconds(5))
            }
        }
        // Again now and then, as the internet comes and goes.
        .task(id: Looking(cell: position.cell, on: model.savesMaps)) {
            #if DEBUG
            if UserDefaults.standard.string(forKey: "demo") != nil { return }
            #endif
            while !Task.isCancelled { streets.auto(position.here, model); try? await Task.sleep(for: .seconds(20)) }
        }
        .onChange(of: model.now.asking.count) { was, n in if n > was, !meeting { model.say("Someone scanned your code. Tap +, then Meet someone, to add them.") } }
        .onChange(of: model.saveMaps) { streets.again() }
        .sheet(item: $warning) { Warn(spot: $0, position: position, streets: streets) }
        #if DEBUG
        .onAppear { if UserDefaults.standard.string(forKey: "demo") .map({ ["menu", "crowdmenu"].contains($0) }) ?? false { menu = true } }
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "newplan" { planning = true } }
        .onAppear { if ["scan", "mycode", "met", "asked", "found", "together", "same"].contains(UserDefaults.standard.string(forKey: "demo")) { meeting = true } }
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "warn" { warning = Spot(east: 1, north: 2) } }
        #endif
    }
    private var leaveText: String {
        let code = model.now.crowd == nil ? "" : " You'll need its code to come back."
        return model.now.crowds.count > 1 ? "Leave \(model.now.crowdName)?\(code) Its messages are erased from this phone." : "Leave this crowd and go back to people nearby?\(code)\n\nThe people you've met stay on your list, but you can only reach each other in the same crowd."
    }
    private var bar: some View {
        HStack(spacing: 0) {
            item(.around, "Map", "map")
            item(.chat, "Chat", "bubble.left")
            Button { if model.now.quiet == nil { menu = true } else { model.say("You're in quiet time. Tap Come back now first.") } } label: {
                Image(systemName: "plus").font(.system(size: 30, weight: .semibold)).foregroundStyle(Color.onSky)
                    .frame(width: 66, height: 66).background(Color.sky, in: .circle).padding(5).background(Color.ink, in: .circle)
                    .overlay(alignment: .topTrailing) { if codeNearby { Dot(size: 16).padding(4) } }
            }
            .buttonStyle(.plain).opacity(menu ? 0 : 1).offset(y: -18).padding(.bottom, -22).frame(width: 88)
            .accessibilityLabel(codeNearby ? "Warn, plan, meet, or bring a crowd together. Someone nearby is showing their code" : "Warn, plan, meet, or bring a crowd together")
            item(.plans, "Plans", "flag")
            item(.people, "People", "person.2")
        }
        .padding(.horizontal, 8).padding(.top, 6)
        .background { Color.ink.ignoresSafeArea().overlay(alignment: .top) { Color.raised.frame(height: 1) } }
    }
    /// Right above the thumb, with the warning first and in its own color, as it can't wait. Biggest in high-risk mode.
    private var choices: some View {
        ZStack(alignment: .bottom) {
            Color.black.opacity(0.65).ignoresSafeArea().onTapGesture { menu = false }.accessibilityHidden(true)
            VStack(spacing: 10) {
                Button { menu = false; warning = Spot() } label: {
                    Label("Send a warning", systemImage: "exclamationmark.triangle.fill").font(model.highRisk ? .title2.bold() : .headline).foregroundStyle(Color.onAmber)
                        .frame(maxWidth: .infinity, minHeight: model.highRisk ? 92 : 58).background(Color.amber, in: .rect(cornerRadius: 18))
                }
                // It shows where you were, so not in high-risk mode.
                if !model.highRisk { row("Share something nice", "camera.fill") { sharing = Spot() }.fixedSize(horizontal: false, vertical: true) }
                HStack(spacing: 10) {
                    choice("Propose a plan", "flag.fill", on: !model.now.contacts.isEmpty) { planning = true }
                    choice("Meet someone", "qrcode.viewfinder") { meeting = true }
                        .overlay(alignment: .topTrailing) { if codeNearby { Dot(size: 12).padding(10).accessibilityLabel("Code shown nearby") } }
                    // An open crowd has no code to pass on.
                    if model.now.crowd != nil { choice("Invite to crowd", "person.badge.plus") { inviting = true } }
                }
                .fixedSize(horizontal: false, vertical: true)
                // In high-risk mode neither people nor places can be followed.
                if !model.highRisk {
                    HStack(spacing: 10) {
                        row("Find someone", "location.north.fill", on: !model.now.contacts.isEmpty) { choosing = true }
                        if model.now.parked == nil { row("Save where I parked", "car.fill") { parking = true } } else { row("Find my car", "car.fill") { toCar = true } }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    // Lighting up can make someone a target there.
                    row("Signal with my screen", "light.max") { signaling = true }.fixedSize(horizontal: false, vertical: true)
                }
                Button { menu = false } label: {
                    Image(systemName: "plus").font(.system(size: 30, weight: .semibold)).foregroundStyle(turned ? Color.paper : .onSky).rotationEffect(.degrees(turned ? 45 : 0))
                        .frame(width: 66, height: 66).background(turned ? Color.raised : .sky, in: .circle)
                }
                    .accessibilityLabel("Close").padding(.top, 6)
            }
            .buttonStyle(.plain).padding(.horizontal, 16).padding(.bottom, 8).offset(y: turned ? 0 : 14)
        }
        .onAppear { if reduce || model.highRisk { turned = true } else { withAnimation(.spring(duration: 0.32, bounce: 0.3)) { turned = true } } }
        .onDisappear { turned = false }
        .transition(.opacity).accessibilityAddTraits(.isModal)
    }
    private var codeNearby: Bool { !model.now.nearby.isEmpty || !model.now.asking.isEmpty }
    private func choice(_ name: String, _ icon: String, on: Bool = true, _ go: @escaping () -> Void) -> some View {
        Button { menu = false; go() } label: {
            VStack(spacing: 6) { Image(systemName: icon).font(.title2).frame(height: 28); Text(name).font(.subheadline.weight(.semibold)).multilineTextAlignment(.center) }
                .padding(10).frame(maxWidth: .infinity, minHeight: 96, maxHeight: .infinity).opacity(on ? 1 : 0.6).contentShape(.rect)
        }
        // Outside the button, or it fades too and what's underneath shows through.
        .disabled(!on).background(Color.raised, in: .rect(cornerRadius: 18))
    }
    private func row(_ name: String, _ icon: String, on: Bool = true, _ go: @escaping () -> Void) -> some View {
        Button { menu = false; go() } label: { Label(name, systemImage: icon).font(.subheadline.weight(.semibold)).padding(.horizontal, 8).frame(maxWidth: .infinity, minHeight: 58, maxHeight: .infinity).opacity(on ? 1 : 0.6).contentShape(.rect) }
            .disabled(!on).background(Color.raised, in: .rect(cornerRadius: 18))
    }
    private func item(_ t: Tab, _ name: String, _ icon: String) -> some View {
        let on = model.tab == t, new = t == .chat && (!model.now.unread.isEmpty || model.newPin)
        return Button { model.tab = t } label: {
            VStack(spacing: 3) { Image(systemName: icon).symbolVariant(on ? .fill : .none).font(.system(size: 21)).frame(height: 26).overlay(alignment: .topTrailing) { if new { Dot(size: 12).offset(x: 5, y: -2) } }; Text(name).font(.caption2.weight(.medium)) }
                .foregroundStyle(on ? Color.sky : Color.quiet).frame(maxWidth: .infinity, minHeight: 50).contentShape(.rect)
        }
        .buttonStyle(.plain).accessibilityLabel(new ? "\(name), new messages" : name).accessibilityAddTraits(on ? .isSelected : [])
    }
}
/// All crowds we're in. The one picked is what every screen shows, and where everything goes.
struct CrowdBar: View {
    @Environment(Model.self) private var model
    var body: some View {
        ScrollViewReader { to in
            ScrollView(.horizontal) {
                HStack(spacing: 8) { ForEach(model.now.crowds, id: \.id) { one($0).id($0.id) } }.padding(.horizontal, 16)
            }
            .scrollIndicators(.hidden)
            .onChange(of: model.here?.id, initial: true) { _, id in if let id { withAnimation { to.scrollTo(id) } } }
        }
        .padding(.vertical, 6)
        .background { Color.ink.ignoresSafeArea(edges: .top).overlay(alignment: .bottom) { Color.raised.frame(height: 1) } }
    }
    private func one(_ c: Joined) -> some View {
        Button { Task { await model.show(c) } } label: {
            HStack(spacing: 6) {
                Image(systemName: c.danger ? "exclamationmark.triangle.fill" : c.code == nil ? "globe" : "person.3.fill").foregroundStyle(c.danger ? Color.amber : c.here ? .onSky : .quiet)
                Text(c.name).lineLimit(1)
                // Of the one on screen, the chat says it already.
                if c.unread > 0 && !c.here { Text(c.unread > 99 ? "99+" : "\(c.unread)").font(.caption.bold().monospacedDigit()).foregroundStyle(Color.ink).padding(.horizontal, 6).frame(minWidth: 20, minHeight: 20).background(Color.paper, in: .capsule) }
            }
            .font(.subheadline.weight(.semibold)).foregroundStyle(c.here ? Color.onSky : .paper).padding(.horizontal, 14).frame(maxWidth: 220, minHeight: 44).fixedSize()
            .background(c.here ? Color.sky : .raised, in: .capsule)
        }
        .buttonStyle(.plain).accessibilityAddTraits(c.here ? .isSelected : [])
        .accessibilityLabel(c.name + (c.danger ? ", new warning" : "") + (c.unread > 0 ? ", \(c.unread) unread" : ""))
    }
}
/// Where something goes that's about to be sent. Only said when there's a choice.
struct GoesTo: View {
    @Environment(Model.self) private var model
    var body: some View { if model.now.crowds.count > 1 { Label("Goes to \(model.now.crowdName)", systemImage: model.now.crowd == nil ? "globe" : "person.3.fill").font(.subheadline.weight(.semibold)).foregroundStyle(Color.sky) } }
}
/// Someone nearby is showing their code.
struct Dot: View {
    let size: CGFloat
    var fill = Color.paper
    var body: some View { Circle().fill(fill).frame(width: size, height: size).overlay { Circle().stroke(Color.ink, lineWidth: 2) } }
}
/// Impossible to miss, since no warnings get through.
struct Hushed: View {
    @Environment(Model.self) private var model
    let until: UInt64
    @State private var coming = false
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Quiet until \(Date(timeIntervalSince1970: Double(until)), style: .time)").font(.headline)
            Text("No warnings or messages reach you. Open Crowdhum then, and you're back as someone new.").font(.subheadline)
            Button { coming = true; Task { await model.comeBack(); coming = false } } label: {
                Text("Come back now").font(.headline).foregroundStyle(Color.paper).frame(maxWidth: .infinity, minHeight: 48).background(Color.ink, in: .rect(cornerRadius: 12))
            }
            .buttonStyle(.plain).disabled(coming)
        }
        .foregroundStyle(Color.onAmber).padding(16).frame(maxWidth: .infinity, alignment: .leading)
        .background { Color.amber.ignoresSafeArea(edges: .top) }
    }
}
enum Tab: String { case around, chat, plans, people }
