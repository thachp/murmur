import SwiftUI

/// The whole screen in one color with one big word, for people close by who can't hear us. Nothing is sent.
enum Signal: String, CaseIterable, Identifiable {
    case help = "HELP", hurt = "HURT", ok = "I'M OK", here = "I'M HERE", love = "LOVE"
    var id: Self { self }
    var icon: String { switch self { case .help: "hand.raised.fill"; case .hurt: "cross.fill"; case .ok: "checkmark"; case .here: "figure.wave"; case .love: "heart.fill" } }
    var fill: Color { switch self { case .help: Color(0xD90416); case .hurt: Color(0xFFB300); case .ok: Color(0x12C95B); case .here: Color(0x1560E8); /* Light, to be far from the red one. */ case .love: Color(0xFF8AC4) } }
    /// Readable from far away, also for people who can't tell the colors apart.
    var ink: Color { self == .help || self == .here ? .white : .black }
}

struct Signals: View {
    @Environment(\.scenePhase) private var phase
    let close: () -> Void
    @State private var on = Signal(rawValue: UserDefaults.standard.string(forKey: "signal") ?? "")
    /// How bright the screen was.
    @State private var was: CGFloat?
    var body: some View {
        Group {
            if let on { Lit(s: on) { self.on = nil } } else { choices }
        }
        .onChange(of: on != nil && phase == .active, initial: true) { _, lit in light(lit) }
        .onDisappear { light(false) }
    }
    private func light(_ lit: Bool) {
        guard let screen = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.screen }).first else { return }
        if lit, was == nil { was = screen.brightness; screen.brightness = 1 }
        else if !lit, let w = was { screen.brightness = w; was = nil }
    }
    private var choices: some View {
        VStack(spacing: 10) {
            HStack { Text("Signal").font(.title2.bold()); Spacer(); Button("Close", action: close).font(.headline).foregroundStyle(Color.sky).frame(minHeight: 44) }
            Text("Lights up your whole screen so people close by can see you. Nothing is sent, and it doesn't call for help.").font(.subheadline).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 6)
            ForEach(Signal.allCases) { s in
                Button { on = s } label: {
                    HStack(spacing: 16) { Image(systemName: s.icon).frame(width: 50); Text(s.rawValue); Spacer() }
                        .font(.system(size: 32, weight: .heavy)).foregroundStyle(s.ink).padding(.horizontal, 20)
                        .frame(maxWidth: .infinity, maxHeight: .infinity).background(s.fill, in: .rect(cornerRadius: 18))
                }.buttonStyle(.plain)
            }
        }
        .padding(16).foregroundStyle(Color.paper).background(Color.ink)
    }
}

private struct Lit: View {
    @Environment(\.accessibilityReduceMotion) private var reduce
    let s: Signal, stop: () -> Void
    @State private var dim = false
    var body: some View {
        ZStack {
            // Slow and never fully dark: fast flashing can set off a seizure.
            s.fill.overlay(Color.black.opacity(dim ? 0.3 : 0)).ignoresSafeArea()
            VStack(spacing: 20) {
                Image(systemName: s.icon).font(.system(size: 130, weight: .heavy)).accessibilityHidden(true)
                Text(s.rawValue.replacingOccurrences(of: " ", with: "\n")).font(.system(size: 150, weight: .black)).multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.3)
            }
            .padding(.horizontal, 12)
            VStack { Spacer(); Text("Tap to stop").font(.headline).padding(.bottom, 12) }
        }
        .foregroundStyle(s.ink).contentShape(.rect).onTapGesture(perform: stop)
        .statusBarHidden().persistentSystemOverlays(.hidden)
        .accessibilityElement(children: .ignore).accessibilityLabel("\(s.rawValue). Tap to stop").accessibilityAddTraits(.isButton).accessibilityAction { stop() }
        .onAppear { if !reduce { withAnimation(.easeInOut(duration: 1.2).repeatForever(autoreverses: true)) { dim = true } } }
    }
}
