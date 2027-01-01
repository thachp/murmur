import SwiftUI

/// Someone asks to stay together, or we may have lost them. Above every screen, as both can't wait.
struct StayBar: View {
    @Environment(Model.self) private var model
    let who: Staying
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(who.agreed ? "You may have lost \(who.name)" : "\(who.name) wants to stay together").font(.headline)
            if who.agreed {
                Text(who.last.map { "Last in reach at \(Date(timeIntervalSince1970: Double($0)).formatted(date: .omitted, time: .shortened)). You'll see it here when they're back." } ?? "").font(.subheadline).foregroundStyle(Color.quiet)
                HStack(spacing: 10) {
                    Button("Find") { let c = who.code; Task { await model.act { try $0.find(code: c) } } }.buttonStyle(Small())
                    Button("Stop watching") { answer(false) }.frame(minHeight: 44).padding(.horizontal, 8).foregroundStyle(Color.sky)
                }
            } else {
                Text("If you say yes, you both get an alert when your phones lose each other. It doesn't show where you are.").font(.subheadline).foregroundStyle(Color.quiet)
                HStack(spacing: 10) { Button("Stay together") { answer(true) }.buttonStyle(Small()); Button("Not now") { answer(false) }.frame(minWidth: 90, minHeight: 44).foregroundStyle(Color.sky) }
            }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading).foregroundStyle(Color.paper)
        .background { Color.panel.ignoresSafeArea(edges: .top) }
        .overlay(alignment: .leading) { if who.agreed { Color.amber.frame(width: 4) } }
    }
    private func answer(_ yes: Bool) { let c = who.code; Task { await model.act { try $0.letStay(code: c, yes: yes) } } }
}
