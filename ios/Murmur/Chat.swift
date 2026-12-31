import SwiftUI

struct Chat: View {
    @Environment(Model.self) private var model
    @Environment(\.scenePhase) private var phase
    /// Nil: everyone we've met.
    @State private var to: Contact?
    @State private var text = ""
    @FocusState private var typing: Bool
    @State private var ear = Ear()

    let position: Position

    /// Messages, with warnings and plans in between. Those are for everyone, so not in private chats.
    private enum Entry: Identifiable {
        case line(Line), alert(Alert), plan(Plan)
        var id: String { switch self { case .line(let l): "l" + l.id; case .alert(let a): "a" + a.id; case .plan(let p): "p" + p.id } }
        var at: UInt64 { switch self { case .line(let l): l.at; case .alert(let a): a.at; case .plan(let p): p.at } }
    }
    private var lines: [Entry] {
        var all = model.now.chat.filter { $0.only == to?.name }.map(Entry.line)
        if to == nil {
            // A stranger's only once confirmed, or anyone could fill the chat.
            let met = Set(model.now.contacts.map(\.name))
            func ours(_ from: String, _ sure: Bool) -> Bool { sure || from.isEmpty || met.contains(from) }
            all += model.now.alerts.filter { ours($0.from, $0.sure) }.map(Entry.alert)
            all += model.now.plans.filter { ours($0.from, $0.sure) }.map(Entry.plan)
        }
        return all.sorted { $0.at < $1.at }
    }

    var body: some View {
        VStack(spacing: 0) {
            Header(title: "Chat", under: "Erased after 3 hours")
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    chip("Everyone you've met", nil, icon: "person.3.fill")
                    ForEach(model.now.contacts) { chip($0.name, $0) }
                }
                .padding(.horizontal, 16)
            }
            .scrollIndicators(.hidden).padding(.bottom, 12)
            Divider()
            ScrollView {
                LazyVStack(spacing: 12) {
                    if lines.isEmpty { Text(empty).foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(.top, 60).padding(.horizontal, 30) }
                    ForEach(lines) { e in
                        switch e {
                        case .line(let l): Bubble(line: l)
                        case .alert(let a): AlertRow(a: a, away: a.square.flatMap(position.away)).contentShape(.rect).onTapGesture { model.tab = .around }
                        case .plan(let p): PlanLine(p: p).contentShape(.rect).onTapGesture { model.tab = .plans }
                        }
                    }
                }
                .padding(16)
            }
            .defaultScrollAnchor(lines.isEmpty ? .top : .bottom)
            .scrollDismissesKeyboard(.interactively)
            HStack(alignment: .bottom, spacing: 8) {
                if ear.doing == .nothing {
                    TextField(to.map { "Message only \($0.name)" } ?? "Message \(model.now.contacts.count) people you've met", text: $text, axis: .vertical)
                        // Off, so the phone doesn't learn words from here.
                        .autocorrectionDisabled().lineLimit(1...5).focused($typing)
                        .padding(.horizontal, 18).padding(.vertical, 12).background(Color.panel, in: .rect(cornerRadius: 24)).overlay { RoundedRectangle(cornerRadius: 24).stroke(Color.edge) }
                } else {
                    HStack {
                        Text(ear.doing == .writing ? "Writing it down..." : "Listening, \(Ear.longest - ear.seconds) seconds left").monospacedDigit()
                        Spacer(minLength: 0)
                        if ear.doing == .listening { Button("Cancel") { ear.cancel() } }
                    }
                    .padding(.horizontal, 18).frame(minHeight: 48).background(Color.panel, in: .rect(cornerRadius: 24)).overlay { RoundedRectangle(cornerRadius: 24).stroke(Color.edge) }
                }
                if text.isEmpty { Mic(ear: ear, on: !model.now.contacts.isEmpty) { [was = to?.code] t in if was == nil || was == to?.code { text = t } } } else {
                    Button(action: send) { Image(systemName: "arrow.up").font(.title3.bold()).frame(width: 48, height: 48).foregroundStyle(Color.onSky).background(Color.sky, in: .circle) }
                        .accessibilityLabel("Send").disabled(!ready).opacity(ready ? 1 : 0.4)
                }
            }
            .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, typing ? 8 : 22)
        }
        .background(Color.ink)
        .onChange(of: typing) { _, on in model.typing = on }
        .onDisappear { model.typing = false; ear.cancel() }
        .onChange(of: phase) { _, p in if p == .background { ear.cancel() } }
        .onChange(of: model.now.contacts) { _, all in 
            guard let t = to else { return }
            to = all.first { $0.code == t.code }
            // They're gone. What was meant for them alone must not go to everyone.
            if to == nil { text = ""; ear.cancel() }
        }
    }
    private var ready: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !model.now.contacts.isEmpty }
    private var empty: String {
        if model.now.contacts.isEmpty { return "Meet someone first: tap +, then Meet someone." }
        return to == nil ? "Only people you've met can read this." : "Only the two of you can read this."
    }
    private func chip(_ name: String, _ c: Contact?, icon: String? = nil) -> some View {
        let on = to?.code == c?.code
        return Button { to = c } label: {
            Group { if let icon { Image(systemName: icon) } else { Text(name) } }.font(.subheadline.weight(.semibold)).padding(.horizontal, 16).frame(minHeight: 44).foregroundStyle(on ? Color.ink : Color.paper)
                .background(on ? Color.paper : .clear, in: .capsule).overlay { if !on { Capsule().stroke(Color.edge) } }
        }
        .accessibilityLabel(name).accessibilityAddTraits(on ? .isSelected : [])
    }
    private func send() {
        let (t, code) = (text, to?.code)
        Task {
            guard let away = await model.act({ try $0.chat(text: t, to: code) }) else { return }
            text = ""
            if away > 0 { model.say(away == 1 ? "One person can't get it yet. They will if they turn up within the hour." : "\(away) people can't get it yet. They will if they turn up within the hour.") }
        }
    }
}

private struct PlanLine: View {
    @Environment(Model.self) private var model
    let p: Plan
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "flag.fill").foregroundStyle(p.sure ? Color.amber : Color.quiet)
            VStack(alignment: .leading, spacing: 2) {
                Text(p.what).font(.headline)
                Text("\(p.area), \(clock(p.starts))").font(.subheadline).foregroundStyle(Color.quiet)
                if let s = p.spot { Text("Meet at \(s)").font(.subheadline.bold()).foregroundStyle(Color.amber) }
            }
            Spacer(minLength: 0)
            if !p.backed && p.trouble == nil { Button("Back it") { Task { await model.act { try $0.back(id: p.id) } } }.buttonStyle(Small()) }
        }
        .padding(14).background(Color.panel, in: .rect(cornerRadius: 14))
    }
}

private struct Bubble: View {
    let line: Line
    var body: some View {
        VStack(alignment: line.mine ? .trailing : .leading, spacing: 3) {
            if !line.mine { Text(line.from).font(.footnote.weight(.semibold)).foregroundStyle(Color.sky).padding(.leading, 14) }
            Text(line.text).padding(.horizontal, 14).padding(.vertical, 10).foregroundStyle(line.mine ? Color.onSky : Color.paper)
                .background(line.mine ? Color.sky : Color.raised, in: .rect(cornerRadius: 18))
        }
        .frame(maxWidth: .infinity, alignment: line.mine ? .trailing : .leading).padding(line.mine ? .leading : .trailing, 50)
        .accessibilityElement(children: .combine)
    }
}
