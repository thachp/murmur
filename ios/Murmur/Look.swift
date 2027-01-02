import SwiftUI

extension Color {
    init(_ hex: UInt32) { self.init(red: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255) }
    static let ink = Color(0x10141A), panel = Color(0x161C24), raised = Color(0x222B36), edge = Color(0x465362)
    static let paper = Color(0xF2F4F7), quiet = Color(0xA3AEBB)
    static let amber = Color(0xFFB224), onAmber = Color(0x1F1400)
    static let mint = Color(0x6FDDA6)
    static let sky = Color(0x7CC4FF), onSky = Color(0x071625)
    static let lilac = Color(0xC7A6FF)
    static let coral = Color(0xFF6B5E), onCoral = Color(0x1C0603)
}

/// Someone we've met: their colour, with their first letter or the emoji we picked.
struct Who: View {
    static let colours: [UInt32] = [0xA34A5E, 0x91582A, 0x6B6A24, 0x2F7350, 0x1F7078, 0x3F62A8, 0x6A54B0, 0x944A94]
    let c: Contact
    var size: CGFloat = 40
    var body: some View {
        Text(c.look.isEmpty ? c.name.prefix(1).uppercased() : c.look).font(.system(size: size * (c.look.isEmpty ? 0.42 : 0.52), weight: .semibold))
            .foregroundStyle(Color.paper).frame(width: size, height: size).background(Color(Self.colours[Int(c.colour) % Self.colours.count]), in: .circle).accessibilityHidden(true)
    }
}

struct Big: ButtonStyle {
    var fill = Color.paper, text = Color.ink
    @Environment(\.isEnabled) private var on
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.headline).frame(maxWidth: .infinity, minHeight: 52).foregroundStyle(text)
            .background(fill.opacity(configuration.isPressed ? 0.7 : 1), in: .rect(cornerRadius: 14)).opacity(on ? 1 : 0.4)
    }
}
struct Small: ButtonStyle {
    var fill = Color.raised, text = Color.paper
    @Environment(\.isEnabled) private var on
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.subheadline.weight(.semibold)).padding(.horizontal, 16).frame(minHeight: 44).foregroundStyle(text)
            .background(fill.opacity(configuration.isPressed ? 0.7 : 1), in: .rect(cornerRadius: 12)).opacity(on ? 1 : 0.4)
    }
}

/// Title, a quiet line under it, and the way out.
struct Header: View {
    @Environment(Model.self) private var model
    let title: String
    var under: String?
    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 0) {
                Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
                if let under { Text(under).font(.footnote).foregroundStyle(Color.quiet) }
            }
            Spacer(minLength: 12)
            Modes(plain: !model.highRisk)
            if model.highRisk { HoldToWipe() }
        }
        .frame(minHeight: 48)
        .animation(.snappy, value: model.highRisk)
        // The menu stays in the same place as in Chat.
        .padding(.leading, 20).padding(.trailing, model.highRisk ? 20 : 8).padding(.top, 10).padding(.bottom, 6)
    }
}

/// Everything that isn't needed every day.
struct Modes: View {
    @Environment(Model.self) private var model
    /// Without the circle, where it's next to other circles.
    var plain = false
    private enum Page: String, Identifiable { case invite, how, settings, help, about; var id: Self { self } }
    @State private var open: Page?
    var body: some View {
        Menu {
            // An open crowd has no code to pass on.
            if model.now.crowd != nil { Button("Invite to crowd", systemImage: "person.badge.plus") { open = .invite } }
            // In high-risk mode it's one crowd, and there's no public chat to go back to.
            if model.now.quiet == nil {
                if model.now.crowd == nil || !model.highRisk { Button(model.now.crowd == nil ? "Start or join a crowd" : "Start or join another crowd", systemImage: "person.3") { model.another() } }
                if !model.highRisk, model.now.crowd != nil || model.now.crowds.count > 1 { Button("Leave this crowd", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) { model.leaving = true } }
            }
            Divider()
            Button("How it works", systemImage: "sparkles") { open = .how }
            Button("Settings", systemImage: "gearshape") { open = .settings }
            Button("Help", systemImage: "questionmark.circle") { open = .help }
            Button("About", systemImage: "info.circle") { open = .about }
        } label: {
            Image(systemName: "line.3.horizontal").font(.system(size: 27, weight: .semibold)).foregroundStyle(Color.paper).frame(width: 44, height: 44).background(plain ? Color.clear : .raised, in: .circle).contentShape(.circle)
        }
        .menuOrder(.fixed).accessibilityLabel("Menu")
        .sheet(item: $open) { p in
            switch p {
            case .invite: Invite()
            case .how: Intro(last: "Done") { open = nil }.foregroundStyle(Color.paper).background(Color.ink)
            case .settings: Options()
            case .help: Help()
            case .about: About()
            }
        }
        #if DEBUG
        .onAppear { if let p = Page(rawValue: UserDefaults.standard.string(forKey: "demo") ?? "") { open = p } }
        #endif
    }
}

/// Needs a full second, so a pocket can't do it.
struct HoldToWipe: View {
    @Environment(Model.self) private var model
    @State private var holding = false
    @State private var asking = false
    var body: some View {
        Text("Hold to wipe").font(.subheadline.bold()).lineLimit(1).fixedSize().padding(.horizontal, 16).frame(minHeight: 44)
            .foregroundStyle(Color.onCoral)
            .background { GeometryReader { g in ZStack(alignment: .leading) { Color.coral.opacity(0.75); Color.coral.frame(width: holding ? g.size.width : 0) } }.clipShape(.capsule) }
            .scaleEffect(holding ? 1.08 : 1)
            .animation(holding ? .linear(duration: 1) : .default, value: holding)
            .onLongPressGesture(minimumDuration: 1, maximumDistance: 60) { model.wipe() } onPressingChanged: { holding = $0 }
            .accessibilityElement().accessibilityLabel("Wipe everything").accessibilityAddTraits(.isButton)
            .accessibilityAction { asking = true }
            .confirmationDialog("Erase everything and close Crowdhum? It can't be undone.", isPresented: $asking, titleVisibility: .visible) { Button("Wipe everything", role: .destructive) { model.wipe() } }
    }
}

/// The logo: a flock turning together, one of them amber.
struct Flock: View {
    private static let birds: [(Double, Double, Double, Double)] = [(42.9, 43.6, 244, 0.42), (55.3, 38.4, 305, 0.52), (68, 49.7, 7, 0.62), (62.7, 69.6, 68, 0.72), (39, 74.8, 130, 0.82), (21.2, 53.4, 191, 0.92), (33.1, 24.3, 253, 1.02), (68, 20.8, 314, 1.12)]
    private static let bird = Path { p in
        p.move(to: .init(x: 0, y: 8))
        p.addCurve(to: .init(x: -15, y: -5), control1: .init(x: -3, y: 1), control2: .init(x: -8, y: -3))
        p.addCurve(to: .init(x: 0, y: -1.5), control1: .init(x: -9, y: -9), control2: .init(x: -3, y: -7))
        p.addCurve(to: .init(x: 15, y: -5), control1: .init(x: 3, y: -7), control2: .init(x: 9, y: -9))
        p.addCurve(to: .init(x: 0, y: 8), control1: .init(x: 8, y: -3), control2: .init(x: 3, y: 1))
        p.closeSubpath()
    }
    var body: some View {
        Canvas { c, size in
            c.scaleBy(x: size.width / 100, y: size.height / 100)
            for (i, b) in Self.birds.enumerated() {
                let t = CGAffineTransform(translationX: b.0, y: b.1).rotated(by: b.2 * .pi / 180).scaledBy(x: b.3, y: b.3)
                c.fill(Self.bird.applying(t), with: .color(i == 7 ? .amber : .paper))
            }
        }
        .accessibilityHidden(true)
    }
}

/// Groups of four, easy to read out loud.
func spaced(_ code: String) -> String {
    stride(from: 0, to: code.count, by: 4).map { i in String(code.dropFirst(i).prefix(4)) }.joined(separator: " ")
}
func time(_ t: UInt64) -> Date { Date(timeIntervalSince1970: TimeInterval(t)) }
/// Who something is from, in the middle of a sentence.
func isStranger(_ name: String) -> Bool { name == "Someone you haven't met" }
func sender(_ name: String) -> String { name.isEmpty ? "you" : isStranger(name) ? "someone you haven't met" : name }
/// "today at 18:00", "tomorrow at 18:00" or "Fri 2 Jan at 18:00".
func clock(_ t: UInt64) -> String {
    let d = time(t), at = d.formatted(date: .omitted, time: .shortened)
    if Calendar.current.isDateInToday(d) { return "today at \(at)" }
    if Calendar.current.isDateInTomorrow(d) { return "tomorrow at \(at)" }
    return "\(d.formatted(.dateTime.weekday().day().month())) at \(at)"
}
func ago(_ t: UInt64) -> String {
    let m = Int(Date.now.timeIntervalSince(time(t)) / 60)
    return m < 1 ? "now" : "\(m) min"
}

extension Danger: CaseIterable, Identifiable {
    public static let allCases: [Danger] = [.police, .kettle, .arrests, .gas, .water, .gunfire, .crush, .blocked, .fire, .hurt, .help, .safe]
    /// What can happen at a party or a conference. The rest can still arrive from others.
    static let everyday: [Danger] = [.crush, .hurt, .fire, .blocked, .police, .gunfire, .help, .safe]
    public var id: Self { self }
    var name: String { switch self { case .police: "Police"; case .gas: "Tear gas"; case .gunfire: "Shooting"; case .blocked: "Road blocked"; case .crush: "Crowd crush"; case .arrests: "Arrests"; case .water: "Water cannon"; case .fire: "Fire"; case .hurt: "Someone hurt"; case .kettle: "Boxed in"; case .safe: "Safe here"; case .help: "Need help" } }
    var icon: String { switch self { case .police: "shield.fill"; case .gas: "smoke.fill"; case .gunfire: "burst.fill"; case .blocked: "xmark.octagon.fill"; case .crush: "person.3.fill"; case .arrests: "person.fill.xmark"; case .water: "drop.fill"; case .fire: "flame.fill"; case .hurt: "cross.fill"; case .kettle: "square.dashed.inset.filled"; case .safe: "checkmark.circle.fill"; case .help: "hand.raised.fill" }
    }
    /// Fits inside a square on the map.
    var short: String { switch self { case .police: "Police"; case .gas: "Gas"; case .gunfire: "Shots"; case .blocked: "Road"; case .crush: "Crush"; case .arrests: "Arrest"; case .water: "Water"; case .fire: "Fire"; case .hurt: "Hurt"; case .kettle: "Boxed"; case .safe: "Safe"; case .help: "Help" } }
    /// Everything is amber except the one good thing.
    var fill: Color { self == .safe ? .mint : .amber  }
}
extension Alert: Identifiable {}
extension Plan: Identifiable {}
extension Line: Identifiable {}
extension Contact: Identifiable { public var id: String { code } }

/// A ring that spreads three times from a warning nobody here has seen yet, then stops.
struct Pulse: View {
    @Environment(Model.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduce
    let a: Alert
    @State private var wide = false
    @State private var on = false
    var body: some View {
        RoundedRectangle(cornerRadius: 8).stroke(a.danger == .safe ? Color.mint : .amber, lineWidth: 4)
            .scaleEffect(wide ? 2.4 : 1).opacity(!on || wide ? 0 : 1).allowsHitTesting(false).accessibilityHidden(true)
            // Waits until the map is on screen.
            .task(id: "\(model.tab)\(a.id)\(a.sure)") {
                guard model.tab == .around, model.unseen(a), !reduce else { return }
                on = true
                for _ in 0..<3 {
                    wide = false
                    try? await Task.sleep(for: .milliseconds(60))
                    withAnimation(.easeOut(duration: 0.9)) { wide = true }
                    try? await Task.sleep(for: .seconds(1))
                }
                on = false
            }
    }
}
