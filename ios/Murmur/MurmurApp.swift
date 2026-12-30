import SwiftUI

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

final class Delegate: NSObject, UIApplicationDelegate {
    private var cover: UIWindow?
    /// Hides everything from the app switcher, which keeps a picture of the screen.
    /// A window of its own, so it's also above any open sheet.
    func application(_ app: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(hide), name: UIScene.willDeactivateNotification, object: nil)
        center.addObserver(self, selector: #selector(show), name: UIScene.didActivateNotification, object: nil)
        return true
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
            else if !model.running { Welcome() }
            else if model.now.locked { LockScreen() }
            else { Tabs() }
            if let note = model.note {
                Text(note).font(.subheadline).padding(14).frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.raised, in: .rect(cornerRadius: 14)).padding(.horizontal, 12)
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

struct Tabs: View {
    @Environment(Model.self) private var model
    @State private var position = Position()
    @State private var streets = Streets()
    @State private var warning: Spot?
    var body: some View {
        @Bindable var model = model
        // The system keeps each screen as it was; only its bar is replaced.
        VStack(spacing: 0) {
        TabView(selection: $model.tab) {
            Around(position: position, streets: streets, warning: $warning).toolbar(.hidden, for: .tabBar).tag(Tab.around)
            Chat().toolbar(.hidden, for: .tabBar).tag(Tab.chat)
            Plans().toolbar(.hidden, for: .tabBar).tag(Tab.plans)
            People().toolbar(.hidden, for: .tabBar).tag(Tab.people)
        }
        // Below the screens rather than over them, or it hides what's at their bottom.
        if !model.typing { bar.zIndex(1) }
        }
        .sheet(item: $warning) { Warn(spot: $0, position: position, streets: streets) }
        #if DEBUG
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "warn" { warning = Spot(east: 1, north: 2) } }
        #endif
    }
    private var bar: some View {
        HStack(spacing: 0) {
            item(.around, "Map", "map")
            item(.chat, "Chat", "bubble.left")
            Button { warning = Spot() } label: {
                Image(systemName: "exclamationmark.triangle.fill").font(.system(size: 28)).foregroundStyle(Color.onAmber)
                    .frame(width: 66, height: 66).background(Color.amber, in: .circle).padding(5).background(Color.ink, in: .circle)
            }
            .buttonStyle(.plain).offset(y: -18).padding(.bottom, -22).frame(width: 88)
            .accessibilityLabel("Send a warning")
            item(.plans, "Plans", "flag")
            item(.people, "People", "person.2")
        }
        .padding(.horizontal, 8).padding(.top, 6)
        .background { Color.ink.ignoresSafeArea().overlay(alignment: .top) { Color.raised.frame(height: 1) } }
    }
    private func item(_ t: Tab, _ name: String, _ icon: String) -> some View {
        let on = model.tab == t
        return Button { model.tab = t } label: {
            VStack(spacing: 3) { Image(systemName: icon).symbolVariant(on ? .fill : .none).font(.system(size: 21)).frame(height: 26); Text(name).font(.caption2.weight(.medium)) }
                .overlay(alignment: .topTrailing) { if t == .people, !model.now.nearby.isEmpty { Circle().fill(Color.sky).frame(width: 9, height: 9).offset(x: 6) } }
                .foregroundStyle(on ? Color.sky : Color.quiet).frame(maxWidth: .infinity, minHeight: 50).contentShape(.rect)
        }
        .buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
    }
}
enum Tab: String { case around, chat, plans, people }
