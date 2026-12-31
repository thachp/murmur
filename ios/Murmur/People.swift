import CoreBluetooth
import SwiftUI

struct People: View {
    @Environment(Model.self) private var model
    @State private var removing: Contact?

    var body: some View {
        let now = model.now
        VStack(spacing: 0) {
            Header(title: "People", under: now.contacts.count == 1 ? "1 person you've met" : "\(now.contacts.count) people you've met")
            List {
                Group {
                if CBManager.authorization == .denied {
                    Section { Text("Bluetooth is off for Crowdhum. Turn it on in Settings, or nobody can reach you.").foregroundStyle(Color.coral) }
                }
                if now.contacts.isEmpty { Section { Text("Tap + to meet someone. You scan each other's codes, face to face.").foregroundStyle(Color.quiet) } }
                if !now.contacts.isEmpty { Section {
                    ForEach(now.contacts) { c in
                        HStack(spacing: 4) {
                            LabeledContent(c.name) { if !c.reachable { Text("Can't reach them now") } }
                            Button { removing = c } label: { Image(systemName: "person.badge.minus").foregroundStyle(Color.quiet).frame(width: 44, height: 44) }
                                .buttonStyle(.plain).accessibilityLabel("Remove \(c.name)")
                        }
                        .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 8))
                    }
                } footer: { if now.contacts.contains(where: { !$0.reachable }) { Text("If someone can't be reached, check that you're both in the same crowd and have scanned each other's codes.") } } }
                }
                .listRowBackground(Color.panel)
            }
            .scrollContentBackground(.hidden).contentMargins(.top, 4, for: .scrollContent).contentMargins(.bottom, 30, for: .scrollContent)
        }
        .background(Color.ink)
        .confirmationDialog(removing.map { "Remove \($0.name)? Their warnings stop counting for you, and your messages with them are erased from this phone. They aren't told. To undo it, meet again." } ?? "", isPresented: Binding { removing != nil } set: { if !$0 { removing = nil } }, titleVisibility: .visible, presenting: removing) { c in
            Button("Remove \(c.name)", role: .destructive) { Task { if await model.act({ try $0.remove(code: c.code) }) != nil { model.say("\(c.name) is removed.") } } }
        }
    }
}

/// Behind the cog: everything about the app itself.
struct Options: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var locking = false
    @State private var burning = false
    @State private var erasing = false

    var body: some View {
        @Bindable var model = model
        let now = model.now
        NavigationStack {
            List {
                Group {
                Section { Toggle("High-risk mode", isOn: $model.highRisk) } footer: { Text("Hold to wipe on every screen, no public chat.").foregroundStyle(Color.quiet) }
                Section {
                    if now.canLock {
                        Button("Lock now") { Task { await model.act { try $0.lock() } } }.foregroundStyle(Color.sky)
                        Picker("When I leave the app", selection: $model.lockOnLeaving) { Text("Lock it").tag(true); Text("Stay open and alert me").tag(false) }
                    }
                    // Someone can hold a phone up to your face, so not offered in high-risk mode.
                    if let l = Safe.phoneLock, !model.highRisk, !(now.canLock && model.phoneLocked) { Button(now.canLock ? "Unlock with \(l) instead" : "Lock Crowdhum with \(l)") { Task { await model.lockWithPhone() } }.foregroundStyle(Color.sky) }
                    if !now.canLock || model.phoneLocked { Button(now.canLock ? "Use a passphrase instead" : "Lock Crowdhum with a passphrase") { locking = true }.foregroundStyle(Color.sky) }
                } footer: { Group { Text(!now.canLock ? (model.highRisk ? "Without a lock, everything is gone when Crowdhum closes." : "Saved on this phone, encrypted: your people, crowd and messages. Anyone who can open your phone can open Crowdhum too, unless you lock it.") : "Saved on this phone, encrypted. In the background, Crowdhum finds new people slowly." + (!model.phoneLocked ? "" : model.highRisk ? " Someone could make you unlock with your face. A passphrase is safer." : " If you turn off your phone's passcode, what's saved can't be opened again.")) }.foregroundStyle(Color.quiet) }
                Section { Toggle("Save maps automatically", isOn: $model.saveMaps).disabled(model.highRisk) } footer: { Text("The street map around you, and the next one near its edge. About 20 MB each, also over mobile data. The map server sees your internet address and which 20 km area you're in. Never by itself in high-risk mode.").foregroundStyle(Color.quiet) }
                Section {
                    Toggle("Keep the screen on", isOn: $model.stayAwake)
                    Button("Bluetooth status") { Task { await model.act { $0.status() } } }.foregroundStyle(Color.sky)
                } footer: { Text("Crowdhum finds new people much faster while it's on the screen.").foregroundStyle(Color.quiet) }
                Section {
                    Button("Become someone new", role: .destructive) { burning = true }.foregroundStyle(Color.coral)
                    Button("Erase everything", role: .destructive) { erasing = true }.foregroundStyle(Color.coral)
                }
                }
                .listRowBackground(Color.panel)
            }
            .scrollContentBackground(.hidden).background(Color.ink)
            .navigationTitle("Settings").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
            // The usual place for it is behind this sheet.
            .safeAreaInset(edge: .bottom) {
                if let note = model.note {
                    Text(note).font(.subheadline).padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Color.raised, in: .rect(cornerRadius: 14)).padding(12)
                        .onTapGesture { model.note = nil }
                }
            }
            .animation(.default, value: model.note)
        }
        .confirmationDialog("Forget everyone you've met and every message? People near you are told to stop trusting the old you.\n\nThen Crowdhum goes quiet for about 20 minutes, so it's harder to link the new you to the old. No warnings reach you in that time.", isPresented: $burning, titleVisibility: .visible) {
            Button("Become someone new", role: .destructive) { dismiss(); Task { await model.burn(quiet: true) } }
            Button("Skip the quiet time", role: .destructive) { dismiss(); Task { await model.burn(quiet: false) } }
        }
        .confirmationDialog("Erase everything and close Crowdhum? It can't be undone.", isPresented: $erasing, titleVisibility: .visible) { Button("Erase everything", role: .destructive) { model.wipe() } }
        .sheet(isPresented: $locking) { Passphrase() }
        .onChange(of: now.locked) { _, l in if l { dismiss() } }
    }
}

/// Both halves of meeting someone: scan theirs, show yours.
struct Meet: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var mine = false
    @State private var found: String?
    @State private var laptop = false
    @State private var cheering = false
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Picker("", selection: $mine) { Text("Scan").tag(false); Text("My code").tag(true) }.pickerStyle(.segmented).controlSize(.large).labelsHidden()
                Button { dismiss() } label: { Image(systemName: "xmark").font(.headline).frame(width: 44, height: 44).background(Color.raised, in: .circle) }.buttonStyle(.plain).accessibilityLabel("Close")
            }
            .padding(16)
            if let found { Name(code: found) { self.found = nil; mine = true; cheer() } cancel: { self.found = nil } }
            else if mine { code } else { scan }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .foregroundStyle(Color.paper).background(Color.ink)
        // Notes from the core show up behind this screen otherwise.
        .overlay(alignment: .bottom) { if let n = model.note { Text(n).font(.subheadline).padding(14).background(Color.raised, in: .rect(cornerRadius: 14)).padding(16).onTapGesture { model.note = nil } } }
        .overlay {
            if cheering {
                Image(systemName: "checkmark.circle.fill").font(.system(size: 130)).symbolRenderingMode(.palette).foregroundStyle(Color.ink, Color.mint)
                    .shadow(radius: 20).transition(reduce ? .opacity : .scale(scale: 0.3).combined(with: .opacity)).allowsHitTesting(false).accessibilityHidden(true)
            }
        }
        .sensoryFeedback(.success, trigger: cheering) { _, on in on }
        .onChange(of: model.now.locked) { _, l in if l { dismiss() } }
        #if DEBUG
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "mycode" { mine = true } }
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "met" { mine = true; Task { try? await Task.sleep(for: .seconds(2)); cheer() } } }
        #endif
    }

    /// They're added. Not in high-risk mode, where a buzz should only ever mean danger.
    private func cheer() {
        guard !model.highRisk else { return }
        withAnimation(.spring(duration: 0.35, bounce: 0.4)) { cheering = true }
        Task { try? await Task.sleep(for: .seconds(1.3)); withAnimation { cheering = false } }
    }

    private var scan: some View {
        VStack(spacing: 16) {
            Lens { t in
                switch readQr(text: t) {
                case .person(let c): if c == model.now.myCode { model.say("That's your own code.") } else { found = c }
                case .crowd: model.say(model.now.crowd == nil ? "That's a crowd invitation. Tap +, then Start or join a crowd." : "That's a crowd invitation. You're already in a crowd.")
                case .other: model.say("That isn't a Crowdhum code.")
                }
            }
            .clipShape(.rect(cornerRadius: 20))
            Text("Scan the code on their phone or laptop").foregroundStyle(Color.quiet)
            ForEach(model.now.nearby.prefix(2), id: \.self) { c in
                VStack(alignment: .leading, spacing: 8) {
                    Text("Shown nearby. Does every letter match their screen?").font(.subheadline.weight(.semibold))
                    Text(spaced(c)).font(.callout.monospaced())
                    Button("It matches") { found = c }.buttonStyle(Small())
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(.horizontal, 16).padding(.bottom, 24)
    }

    private var code: some View {
        ScrollView {
            VStack(spacing: 20) {
                QR(text: personQr(code: model.now.myCode)).frame(maxWidth: 300).padding(.top, 40)
                Text("Let them scan this, face to face").foregroundStyle(Color.quiet)
                if laptop {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Sent to laptops nearby. Every letter must match on their screen:").font(.subheadline)
                        Text(spaced(model.now.myCode)).font(.callout.monospaced())
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                Button(laptop ? "Send it again" : "They're on a laptop") {
                    laptop = true
                    Task {
                        guard let n = await model.act({ try $0.showCode() }) else { return }
                        model.say(n == 0 ? "Nobody is connected yet. It goes to anyone who connects in the next 2 minutes." : "Sent to \(n == 1 ? "1 device" : "\(n) devices").")
                    }
                }
                .buttonStyle(Small())
            }
            .padding(.horizontal, 24)
        }
    }
}

private struct Name: View {
    @Environment(Model.self) private var model
    let code: String
    let done: () -> Void, cancel: () -> Void
    @State private var name = ""
    @State private var twice = false
    @FocusState private var typing: Bool
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("What will you call them?").font(.title2.bold())
            TextField("Nickname, only you see it", text: $name).autocorrectionDisabled().focused($typing).onSubmit { save() }
                .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
            Button("Add them") { save() }.buttonStyle(Big()).disabled(name.isEmpty)
            Button("Cancel", action: cancel).frame(maxWidth: .infinity, minHeight: 44)
            Spacer()
        }
        .padding(20).onAppear { typing = true }
        // One person must never count as two, or they could confirm a warning alone.
        .confirmationDialog("You already know someone called \(name). Is this the same person? They get a new code when they erase Crowdhum, or when it closes without a lock in high-risk mode.", isPresented: $twice, titleVisibility: .visible) {
            Button("Same person, new code") { save(again: true) }
            Button("Someone else, I'll pick another name") { typing = true }
        }
    }
    private func save(again: Bool = false) {
        let (c, n) = (code, name)
        let same = n.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !again, model.now.contacts.contains(where: { $0.name.lowercased() == same && $0.code != c }) { twice = true; return }
        Task { if await model.act({ again ? try $0.meetAgain(code: c, name: n) : try $0.meet(code: c, name: n) }) != nil { model.say("\(n) is added. Now let them scan yours."); done() } }
    }
}

struct Invite: View {
    let crowd: String
    var body: some View {
        VStack(spacing: 20) {
            QR(text: crowdQr(code: crowd)).frame(maxWidth: 280)
            Text(crowd).font(.title3.monospaced().bold()).multilineTextAlignment(.center)
            Text("Anyone with this code can see who is nearby. Only show it to people you'd bring along.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
        }
        .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity).foregroundStyle(Color.paper).background(Color.ink)
    }
}

/// From the open crowd to one with a code, without closing the app.
struct OwnCrowd: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var scanning = false
    @State private var busy = false
    /// Just started, so now it's time to invite people.
    @State private var started: String?
    var body: some View {
        if let started { Invite(crowd: started) } else {
            NavigationStack {
                ScrollView {
                    VStack(spacing: 14) {
                        Text("You'll leave the chat with people nearby. The people you've met stay on your list, but you can only reach each other once they join the same crowd.").foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 8)
                        Button("Start a new crowd") { let c = newCrowdCode(); go(c) { started = c } }.buttonStyle(Big(fill: .sky, text: .onSky))
                        Text("Or join one").font(.headline).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 20)
                        Button("Scan an invitation") { scanning = true }.buttonStyle(Big(fill: .raised, text: .paper))
                        TextField("Crowd code", text: $code).textInputAutocapitalization(.characters).autocorrectionDisabled().font(.title3.monospaced())
                            .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                        Button("Join") { join(code) }.buttonStyle(Big(fill: .raised, text: .paper)).disabled(code.isEmpty)
                        // The usual place for it is behind this sheet.
                        if let note = model.note { Text(note).foregroundStyle(Color.coral).frame(maxWidth: .infinity, alignment: .leading) }
                    }
                    .padding(24)
                }
                .disabled(busy).overlay { if busy { ProgressView().controlSize(.large) } }
                .foregroundStyle(Color.paper).background(Color.ink)
                .navigationTitle("Your own crowd").navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) } }
            }
            .interactiveDismissDisabled(busy)
            .sheet(isPresented: $scanning) {
                Scanner(title: "Scan the invitation") { if case .crowd(let c) = $0 { scanning = false; join(c); return true }; return false }
            }
        }
    }
    private func join(_ c: String) { go(c) { dismiss(); model.say("You're in. The people you've met can reach you once they join too.") } }
    private func go(_ c: String, then: @escaping () -> Void) {
        busy = true
        Task { let ok = await model.move(to: c); busy = false; if ok { then() } }
    }
}

struct Passphrase: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var one = ""
    @State private var two = ""
    @State private var saving = false
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    SecureField("Passphrase", text: $one)
                    SecureField("The same again", text: $two)
                } footer: { Text(!two.isEmpty && one != two ? "They don't match yet." : "At least 10 letters; a few random words is best. It can't be recovered, and 5 wrong tries wipe everything.") }
            }
            .scrollContentBackground(.hidden).background(Color.ink)
            .navigationTitle("Passphrase").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Set", action: save).disabled(one.count < 10 || one != two || saving) }
            }
        }
        .foregroundStyle(Color.paper)
    }
    private func save() {
        let p = one
        saving = true
        Task { let ok = await model.lock(with: p); saving = false; if ok { one = ""; two = ""; dismiss() } }
    }
}
