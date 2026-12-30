import CoreBluetooth
import SwiftUI

struct People: View {
    @Environment(Model.self) private var model
    @State private var sheet: Open?
    @State private var burning = false
    enum Open: Identifiable { case scan, invite, passphrase, name(String); var id: String { if case .name(let c) = self { c } else { "\(self)" } } }

    var body: some View {
        @Bindable var model = model
        let now = model.now
        VStack(spacing: 0) {
            Header(title: "People", under: now.contacts.count == 1 ? "1 person you've met" : "\(now.contacts.count) people you've met")
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if CBManager.authorization == .denied { box { Text("Bluetooth is off for murmur").font(.headline); Text("Nothing can reach you without it. Turn it on in Settings.").foregroundStyle(Color.quiet) } }
                    VStack(spacing: 10) {
                        QR(text: personQr(code: now.myCode)).frame(maxWidth: 240)
                        Text("Let them scan this").font(.headline)
                        Text("Only face to face. Then scan theirs, so you can read each other's messages.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    Button("Scan their code") { sheet = .scan }.buttonStyle(Big())
                    DisclosureGroup("Meeting someone on a laptop?") {
                        VStack(alignment: .leading, spacing: 10) {
                            Text("Ask them to type /share, then scan their screen. For their side, show your code on nearby screens. They must check that every letter matches:")
                            Text(spaced(now.myCode)).font(.callout.monospaced()).foregroundStyle(Color.paper)
                            Button("Show my code on nearby screens") {
                                Task {
                                    guard let n = await model.act({ try $0.showCode() }) else { return }
                                    model.say(n == 0 ? "Nobody is connected yet. Your code goes to anyone who connects in the next 2 minutes." : "Sent to \(n == 1 ? "1 device" : "\(n) devices") nearby. Check that the letters match.")
                                }
                            }.buttonStyle(Small())
                        }
                        .font(.subheadline).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
                    }
                    .font(.subheadline.weight(.semibold))
                    ForEach(now.nearby, id: \.self) { code in
                        box {
                            Text("Someone nearby is showing this code").font(.headline)
                            Text(spaced(code)).font(.callout.monospaced())
                            Text("Only add them if every letter matches their screen.").font(.subheadline).foregroundStyle(Color.quiet)
                            Button("It matches") { sheet = .name(code) }.buttonStyle(Small())
                        }
                    }
                    if !now.contacts.isEmpty {
                        box {
                            ForEach(now.contacts) { c in
                                HStack { Text(c.name).font(.headline); Spacer(); Text(c.reachable ? "In touch" : "Waiting for them").font(.subheadline).foregroundStyle(Color.quiet) }.frame(minHeight: 36)
                            }
                        }
                    }
                    box {
                        HStack {
                            VStack(alignment: .leading) { Text(now.crowd == nil ? "Open crowd" : "Crowd code").font(.headline); Text(now.crowd == nil ? "Anyone with murmur can see you're here" : "Others need it to find you").font(.subheadline).foregroundStyle(Color.quiet) }
                            Spacer()
                            if now.crowd != nil { Button("Invite") { sheet = .invite }.buttonStyle(Small()) }
                        }
                    }
                    box {
                        HStack {
                            VStack(alignment: .leading) { Text("Lock").font(.headline); Text(now.canLock ? "Encrypts everything at once" : "Choose a passphrase first").font(.subheadline).foregroundStyle(Color.quiet) }
                            Spacer()
                            if now.canLock { Button("Lock now") { Task { await model.act { try $0.lock() } } }.buttonStyle(Small()) }
                            else { Button("Choose") { sheet = .passphrase }.buttonStyle(Small()) }
                        }
                        if now.canLock { Toggle("Lock when I leave the app", isOn: $model.lockOnLeaving) }
                        Toggle("Keep the screen on", isOn: $model.stayAwake)
                        Text("Phones only find each other while murmur is open on screen.").font(.footnote).foregroundStyle(Color.quiet)
                    }
                    HStack {
                        Button("Become someone new") { burning = true }.buttonStyle(Small(fill: .raised, text: .coral))
                        Button("Bluetooth status") { Task { await model.act { $0.status() } } }.buttonStyle(Small())
                    }
                }
                .padding(16)
            }
        }
        .background(Color.ink)
        .confirmationDialog("Forget everyone you've met and every message? People you've met are told to stop trusting the old you.", isPresented: $burning, titleVisibility: .visible) {
            Button("Become someone new", role: .destructive) { Task { await model.act { try $0.burn() } } }
        }
        .sheet(item: $sheet) { s in
            switch s {
            case .scan: Scanner(title: "Scan their code") { if case .person(let c) = $0 { sheet = .name(c); return true }; return false }
            case .invite: Invite(crowd: now.crowd ?? "")
            case .passphrase: Passphrase()
            case .name(let c): Name(code: c)
            }
        }
    }
    private func box<V: View>(@ViewBuilder _ inside: () -> V) -> some View {
        VStack(alignment: .leading, spacing: 10, content: inside).padding(16).frame(maxWidth: .infinity, alignment: .leading).background(Color.panel, in: .rect(cornerRadius: 14))
    }
}

private struct Name: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    let code: String
    @State private var name = ""
    @FocusState private var typing: Bool
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("What will you call them?").font(.title2.bold())
            Text("Only you see this. A nickname is safer than a real name.").foregroundStyle(Color.quiet)
            TextField("Nickname", text: $name).autocorrectionDisabled().focused($typing).onSubmit(save)
                .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
            Button("Add them", action: save).buttonStyle(Big()).disabled(name.isEmpty)
            Spacer()
        }
        .padding(20).padding(.top, 12).foregroundStyle(Color.paper).background(Color.ink).presentationDetents([.medium])
        .onAppear { typing = true }
    }
    private func save() {
        let (c, n) = (code, name)
        Task { if await model.act({ try $0.meet(code: c, name: n) }) != nil { dismiss(); model.say("You now trust \(n). They must add you too before you can read each other's messages.") } }
    }
}

private struct Invite: View {
    let crowd: String
    var body: some View {
        VStack(spacing: 14) {
            Text("Invite to this crowd").font(.title2.bold())
            QR(text: crowdQr(code: crowd)).frame(maxWidth: 240)
            Text(crowd).font(.title3.monospaced().bold()).multilineTextAlignment(.center)
            Text("Anyone with this code can find your crowd and see who is nearby. Only show it to people you'd bring along.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
        }
        .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity).foregroundStyle(Color.paper).background(Color.ink).presentationDetents([.large])
    }
}

private struct Passphrase: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var one = ""
    @State private var two = ""
    @State private var saving = false
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Choose a passphrase").font(.title2.bold())
            Text("At least 10 letters. A few random words is best. It can't be recovered, and 5 wrong tries wipe everything.").foregroundStyle(Color.quiet)
            ForEach([("Passphrase", $one), ("The same again", $two)], id: \.0) { SecureField($0.0, text: $0.1).padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) } }
            if !two.isEmpty && one != two { Text("They don't match yet.").font(.footnote).foregroundStyle(Color.quiet) }
            Button("Set passphrase") {
                let p = one
                saving = true
                Task { let ok = await model.act { try $0.setPassphrase(pass: p) } != nil; saving = false; if ok { one = ""; two = ""; dismiss() } }
            }
            .buttonStyle(Big()).disabled(one.count < 10 || one != two || saving)
            Spacer()
        }
        .padding(20).padding(.top, 12).foregroundStyle(Color.paper).background(Color.ink)
    }
}
