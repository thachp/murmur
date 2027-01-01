import SwiftUI

private let words = ["Barely in reach", "Far", "Getting close", "Close", "Right here"]
private let warmth: [Color] = [.sky, .sky, .amber, .coral, .coral]

/// Looking for someone who said yes: an arrow while they're further away, then by how strong their phone comes in.
struct Finding: View {
    @Environment(Model.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduce
    let who: Seeking
    @State private var began = Date.now.timeIntervalSince1970
    /// What they wrote since, such as where they are.
    private var said: String? { model.now.chat.last { !$0.mine && $0.only != nil && $0.from == who.name && Double($0.at) >= began - 5 }?.text }
    private var trend: String { who.trend > 0 ? "Warmer" : who.trend < 0 ? "Colder" : "Keep walking" }
    private var old: Int { max(0, Int(Date.now.timeIntervalSince1970) - Int(who.placed)) / 60 }
    /// Close by, Bluetooth knows better.
    private var way: Course? { (who.level ?? 0) < 3 ? Course(to: who.place, off: Double(who.off), from: model.position) : nil }
    var body: some View {
        let way = way
        VStack(spacing: 20) {
            Spacer()
            if !who.agreed {
                ProgressView().controlSize(.large).padding(.bottom, 10)
                Text("Asking \(who.name)").font(.largeTitle.bold())
                Text("They have to say yes first.").foregroundStyle(Color.quiet)
            } else if let way {
                let n = who.level.map { min(Int($0), 4) }
                ZStack {
                    ForEach(0..<5, id: \.self) { i in
                        Circle().fill((n.map { warmth[$0] } ?? .sky).opacity(i <= n ?? -1 ? 0.28 : 0.05)).frame(width: 290 - CGFloat(i) * 52)
                    }
                    if let a = way.angle { Arrow(angle: a) } else { Image(systemName: "figure.walk").font(.system(size: 44, weight: .bold)) }
                }
                .accessibilityHidden(true)
                VStack(spacing: 4) { Text(who.name).font(.title3.weight(.semibold)).foregroundStyle(Color.sky); Text(way.far).font(.largeTitle.bold()) }
                Text(old > 0 ? "That's where \(who.name) was \(old) min ago." : way.said).font(.title3).foregroundStyle(Color.quiet)
                Text("It can be off, most of all indoors.").font(.subheadline).foregroundStyle(Color.quiet)
            } else if let l = who.level {
                let n = min(Int(l), 4)
                ZStack {
                    ForEach(0..<5, id: \.self) { i in
                        Circle().fill(warmth[n].opacity(i <= n ? 0.28 : 0.05)).frame(width: 290 - CGFloat(i) * 52)
                    }
                    Image(systemName: who.trend > 0 ? "flame.fill" : who.trend < 0 ? "snowflake" : "figure.walk").font(.system(size: 34, weight: .bold)).contentTransition(.symbolEffect(.replace))
                }
                .animation(reduce ? nil : .easeInOut(duration: 0.5), value: n).accessibilityHidden(true)
                Text(words[n]).font(.largeTitle.bold())
                Text(n == 4 ? "Look around for \(who.name)." : trend).font(.title3).foregroundStyle(Color.quiet)
            } else {
                Image(systemName: "antenna.radiowaves.left.and.right.slash").font(.system(size: 64)).foregroundStyle(Color.quiet).accessibilityHidden(true)
                Text(who.place != nil && model.position?.here != nil ? "Close by" : "No signal yet").font(.largeTitle.bold())
                Text(who.place != nil && model.position?.here != nil ? "\(who.name) should be right around here." : "\(who.name) said yes, but is too far for Bluetooth. Walk around. Walls and metal shelves block it.").foregroundStyle(Color.quiet)
            }
            if let said {
                Text("\(who.name): \(said)").font(.headline).padding(16).frame(maxWidth: .infinity).background(Color.panel, in: .rect(cornerRadius: 14)).padding(.top, 10)
            }
            Spacer()
            Button(!who.agreed ? "Cancel" : who.level == nil ? "Stop looking" : "Found them") { Task { await model.act { try $0.stopFinding() } } }.buttonStyle(Big())
        }
        .multilineTextAlignment(.center).padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
        .foregroundStyle(Color.paper).background(Color.ink)
        // Felt without looking: once for each step closer.
        .sensoryFeedback(trigger: who.level) { was, now in (now ?? 0) > (was ?? 9) ? .impact(weight: .heavy) : nil }
        .onAppear { model.position?.guiding += 1 }.onDisappear { model.position?.guiding -= 1 }
        .onChange(of: model.highRisk) { _, on in if on { Task { await model.act { try $0.stopFinding() } } } }
        .interactiveDismissDisabled()
    }
}

/// Someone looks for us. Above every screen, as it waits for an answer.
struct LookedFor: View {
    @Environment(Model.self) private var model
    let who: Sought
    private let replies = ["I'm staying here", "At the checkout", "At the entrance", "Coming to you"]
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(who.agreed ? "\(who.name) is finding you" : "\(who.name) is looking for you").font(.headline).frame(maxWidth: .infinity, alignment: .leading)
                if who.agreed { Button("Stop") { answer(false) }.font(.headline).frame(minWidth: 44, minHeight: 44).foregroundStyle(Color.sky) }
            }
            if who.agreed {
                Text("Keep Crowdhum open, so their arrow stays right.").font(.subheadline).foregroundStyle(Color.quiet)
                ScrollView(.horizontal, showsIndicators: false) { HStack(spacing: 8) { ForEach(replies, id: \.self) { r in Button(r) { say(r) }.buttonStyle(Small()) } } }
            } else {
                Text("If you say yes, they see where you are and how close, for 20 minutes at most.").font(.subheadline).foregroundStyle(Color.quiet)
                HStack(spacing: 10) { Button("Let them find me") { answer(true) }.buttonStyle(Small()); Button("Not now") { answer(false) }.frame(minWidth: 90, minHeight: 44).foregroundStyle(Color.sky) }
            }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading).foregroundStyle(Color.paper)
        .background { Color.panel.ignoresSafeArea(edges: .top) }
    }
    private func answer(_ yes: Bool) { if yes, let p = model.position, p.here == nil, !p.refused { p.ask() }; let c = who.code; Task { await model.act { try $0.letFind(code: c, yes: yes) } } }
    private func say(_ t: String) { let c = who.code, n = who.name; Task { if await model.act({ try $0.chat(text: t, to: c, re: nil) }) != nil { model.say("Sent to \(n).") } } }
}
