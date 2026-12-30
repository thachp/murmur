import SwiftUI

struct Chat: View {
    @Environment(Model.self) private var model
    /// Nil: everyone we've met.
    @State private var to: Contact?
    @State private var text = ""
    @FocusState private var typing: Bool

    private var lines: [Line] { model.now.chat.filter { $0.only == to?.name } }

    var body: some View {
        VStack(spacing: 0) {
            Header(title: "Chat", under: "Erased after 3 hours")
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    chip("Everyone I've met", nil)
                    ForEach(model.now.contacts) { chip($0.name, $0) }
                }
                .padding(.horizontal, 16)
            }
            .scrollIndicators(.hidden).padding(.bottom, 12)
            Divider()
            ScrollView {
                LazyVStack(spacing: 12) {
                    if lines.isEmpty { Text(empty).foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(.top, 60).padding(.horizontal, 30) }
                    ForEach(lines) { Bubble(line: $0) }
                }
                .padding(16)
            }
            .defaultScrollAnchor(lines.isEmpty ? .top : .bottom)
            .scrollDismissesKeyboard(.interactively)
            HStack(alignment: .bottom, spacing: 8) {
                TextField(to.map { "Message only \($0.name)" } ?? "Message \(model.now.contacts.count) people you've met", text: $text, axis: .vertical)
                    // Off, so the phone doesn't learn words from here.
                    .autocorrectionDisabled().lineLimit(1...5).focused($typing)
                    .padding(.horizontal, 18).padding(.vertical, 12).background(Color.panel, in: .rect(cornerRadius: 24)).overlay { RoundedRectangle(cornerRadius: 24).stroke(Color.edge) }
                Button(action: send) { Image(systemName: "arrow.up").font(.title3.bold()).frame(width: 48, height: 48).foregroundStyle(Color.onSky).background(Color.sky, in: .circle) }
                    .accessibilityLabel("Send").disabled(!ready).opacity(ready ? 1 : 0.4)
            }
            .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, typing ? 8 : 22)
        }
        .background(Color.ink)
        .onChange(of: typing) { _, on in model.typing = on }
        .onDisappear { model.typing = false }
        .onChange(of: model.now.contacts) { _, all in 
            guard let t = to else { return }
            to = all.first { $0.code == t.code }
            // They're gone. What was meant for them alone must not go to everyone.
            if to == nil { text = "" }
        }
    }
    private var ready: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !model.now.contacts.isEmpty }
    private var empty: String {
        if model.now.contacts.isEmpty { return "Meet someone first. The round button scans their code." }
        return to == nil ? "Only people you've met can read this." : "Only the two of you can read this."
    }
    private func chip(_ name: String, _ c: Contact?) -> some View {
        let on = to?.code == c?.code
        return Button { to = c } label: {
            Text(name).font(.subheadline.weight(.semibold)).padding(.horizontal, 16).frame(minHeight: 44).foregroundStyle(on ? Color.ink : Color.paper)
                .background(on ? Color.paper : .clear, in: .capsule).overlay { if !on { Capsule().stroke(Color.edge) } }
        }
        .accessibilityAddTraits(on ? .isSelected : [])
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
