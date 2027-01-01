import CoreBluetooth
import SwiftUI

struct People: View {
    @Environment(Model.self) private var model
    @State private var removing: Contact?
    /// Whose picture we're choosing, by code.
    @State private var dressing: String?

    var body: some View {
        let now = model.now
        VStack(spacing: 0) {
            Header(title: "People", under: now.contacts.count == 1 ? "1 person you've met" : "\(now.contacts.count) people you've met")
            List {
                Group {
                if CBManager.authorization == .denied {
                    Section { Text("Bluetooth is off for Crowdhum. Turn it on in Settings, or nobody can reach you.").foregroundStyle(Color.coral) }
                }
                if now.contacts.isEmpty { Section { Text("Tap + to meet someone. Hold your phones together, or scan a code.").foregroundStyle(Color.quiet) } }
                if !now.contacts.isEmpty { Section {
                    ForEach(now.contacts) { c in
                        HStack(spacing: 4) {
                            Button { dressing = c.code } label: { Who(c: c).padding(.vertical, 6).padding(.trailing, 8).contentShape(.rect) }.buttonStyle(.plain).accessibilityLabel("Choose a picture for \(c.name)")
                            LabeledContent(c.name) { if let s = model.staying(c), !s.lost { HStack(spacing: 5) { Image(systemName: "figure.2").font(.footnote); Text(s.agreed ? "Together" : "Asked") }.foregroundStyle(s.agreed ? Color.mint : .quiet) } else if !c.reachable { Text(model.away(c)) } }
                            Menu {
                                Button("Message", systemImage: "bubble.left") { Task { await model.write(c) } }
                                if c.reachable || c.elsewhere != nil, !model.highRisk { Button("Find", systemImage: "location.north") { Task { await model.act { try $0.find(code: c.code) } } } }
                                if model.staying(c) != nil { Button("Stop staying together", systemImage: "figure.2") { Task { await model.act { try $0.letStay(code: c.code, yes: false) } } } }
                                else if c.reachable || c.elsewhere != nil, !model.highRisk { Button("Stay together", systemImage: "figure.2") { Task { if await model.act({ try $0.stay(code: c.code) }) != nil { model.say("Asked \(c.name). Once they say yes, you both get an alert if your phones lose each other.") } } } }
                                Button("Choose a picture", systemImage: "face.smiling") { dressing = c.code }
                                Divider()
                                Button("Remove", systemImage: "person.badge.minus", role: .destructive) { removing = c }
                            } label: { Image(systemName: "ellipsis").font(.body.bold()).foregroundStyle(Color.quiet).frame(width: 48, height: 48).contentShape(.rect) }
                                .accessibilityLabel("More for \(c.name)")
                        }
                        .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 8))
                    }
                } footer: { if now.contacts.contains(where: { !$0.reachable && $0.elsewhere == nil }) { Text("If someone can't be reached, check that you're both in the same crowd and have added each other.") } } }
                }
                .listRowBackground(Color.panel)
            }
            .scrollContentBackground(.hidden).contentMargins(.top, 4, for: .scrollContent).contentMargins(.bottom, 30, for: .scrollContent)
        }
        .background(Color.ink)
        .sheet(isPresented: Binding { dressing != nil } set: { if !$0 { dressing = nil } }) { if let c = now.contacts.first(where: { $0.code == dressing }) { Dress(c: c) { dressing = nil } } }
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "look" { dressing = now.contacts.first?.code } }
        .confirmationDialog(removing.map { "Remove \($0.name)? Their warnings stop counting for you, and your messages with them are erased from this phone. They aren't told. To undo it, meet again." } ?? "", isPresented: Binding { removing != nil } set: { if !$0 { removing = nil } }, titleVisibility: .visible, presenting: removing) { c in
            Button("Remove \(c.name)", role: .destructive) { Task { if await model.act({ try $0.remove(code: c.code) }) != nil { model.say("\(c.name) is removed.") } } }
        }
    }
}

/// Pick an emoji for someone, or go back to their letter.
private struct Dress: View {
    @Environment(Model.self) private var model
    let c: Contact
    let done: () -> Void
    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                Who(c: c, size: 88).padding(.top, 28)
                VStack(spacing: 4) { Text(c.name).font(.title2.bold()); Text("Only you see this.").foregroundStyle(Color.quiet) }
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 6), spacing: 4) {
                    ForEach(looks(), id: \.self) { l in
                        Button { pick(l) } label: { Text(l).font(.system(size: 30)).frame(width: 50, height: 50).background(c.look == l ? Color.sky : .clear, in: .circle) }
                            .buttonStyle(.plain).accessibilityAddTraits(c.look == l ? .isSelected : [])
                    }
                }
                if !c.look.isEmpty { Button("Use their letter") { pick(nil) }.foregroundStyle(Color.sky).frame(minHeight: 44) }
            }
            .padding(.horizontal, 20).padding(.bottom, 20)
        }
        .foregroundStyle(Color.paper).presentationDetents([.medium, .large]).presentationDragIndicator(.visible).presentationBackground(Color.panel)
    }
    private func pick(_ l: String?) { Task { if await model.act({ try $0.setLook(code: c.code, look: l) }) != nil { done() } } }
}

/// Settings, from the menu.
struct Options: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var locking = false
    @State private var burning = false
    @State private var erasing = false
    /// High-risk mode would take us out of our other crowds.
    @State private var narrowing = false

    var body: some View {
        @Bindable var model = model
        let now = model.now
        NavigationStack {
            List {
                Group {
                Section { Toggle("High-risk mode", isOn: Binding { model.highRisk } set: { if $0 && now.crowds.count > 1 { narrowing = true } else { model.highRisk = $0 } }).confirmationDialog("High-risk mode uses one crowd. Only \(now.crowdName), the one on screen, stays. You leave the others, and their messages are erased from this phone.", isPresented: $narrowing, titleVisibility: .visible) { Button("Turn it on", role: .destructive) { model.highRisk = true } } } footer: { Text("Hold to wipe on every screen, no public chat.").foregroundStyle(Color.quiet) }
                if !model.highRisk { Section { MyName() } footer: { Text("Filled in for people you meet. Nobody else sees it.").foregroundStyle(Color.quiet) } }
                Section {
                    if now.canLock {
                        Button("Lock now") { Task { await model.act { try $0.lock() } } }.foregroundStyle(Color.sky)
                        Picker("When I leave the app", selection: $model.lockOnLeaving) { Text("Lock it").tag(true); Text("Stay open and alert me").tag(false) }
                    }
                    // Someone can hold a phone up to your face, so not offered in high-risk mode.
                    if let l = Safe.phoneLock, !model.highRisk, !(now.canLock && model.phoneLocked) { Button(now.canLock ? "Unlock with \(l) instead" : "Lock Crowdhum with \(l)") { Task { await model.lockWithPhone() } }.foregroundStyle(Color.sky) }
                    if !now.canLock || model.phoneLocked { Button(now.canLock ? "Use a passphrase instead" : "Lock Crowdhum with a passphrase") { locking = true }.foregroundStyle(Color.sky) }
                } footer: { Group { Text(!now.canLock ? (model.highRisk ? "Without a lock, everything is gone when Crowdhum closes." : "Saved on this phone, encrypted: your people, crowd and messages. Anyone who can open your phone can open Crowdhum too, unless you lock it.") : "Saved on this phone, encrypted. In the background, Crowdhum finds new people slowly." + (!model.phoneLocked ? "" : model.highRisk ? " Someone could make you unlock with your face. A passphrase is safer." : " If you turn off your phone's passcode, what's saved can't be opened again.")) }.foregroundStyle(Color.quiet) }
                if !model.highRisk { Section { Toggle("Public chat and pins", isOn: $model.publicOn) } footer: { Text("Read and write with anyone around, strangers too. They see a made-up name, not yours. Off, you don't see those messages or pins. Pins from people you've met show either way. Warnings reach you either way." + (now.crowds.count > 1 ? " This counts for all your crowds." : "")).foregroundStyle(Color.quiet) } }
                if !model.highRisk { Section { Toggle("Message alerts", isOn: $model.messageAlerts) } footer: { Text("A soft buzz and who it's from, for people you've met. Not for Public or reactions. Warnings always alert you." + (now.canLock && model.lockOnLeaving ? " While Crowdhum is locked, nothing can alert you." : "")).foregroundStyle(Color.quiet) } }
                Section { Toggle("Save maps automatically", isOn: $model.saveMaps).disabled(model.highRisk) } footer: { Text("The street map around you, and the next one near its edge. About 20 MB each, also over mobile data. The map server sees your internet address and which 20 km area you're in. Never by itself in high-risk mode.").foregroundStyle(Color.quiet) }
                Section { Picker("Voice typing", selection: $model.tongue) { ForEach(Tongue.allCases) { Text($0.name).tag($0) } } } footer: { Text("The language you speak when you tap the microphone. It works without internet.").foregroundStyle(Color.quiet) }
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

/// Ways to meet someone: hold the phones together, scan theirs, show yours.
struct Meet: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    private enum Way { case together, scan, mine }
    @State private var way = Way.together
    @State private var found: Person?
    /// The code on the screen, with our name and a fresh secret.
    @State private var card: String?
    @State private var laptop = false
    @State private var cheering = false
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Picker("", selection: $way) { if !model.highRisk { Text("Together").tag(Way.together) }; Text("Scan").tag(Way.scan); Text("My code").tag(Way.mine) }.pickerStyle(.segmented).controlSize(.large).labelsHidden()
                Button { dismiss() } label: { Image(systemName: "xmark").font(.headline).frame(width: 44, height: 44).background(Color.raised, in: .circle) }.buttonStyle(.plain).accessibilityLabel("Close")
            }
            .padding(16)
            if let found { Name(who: found, asking: false) { scanned($0) } cancel: { self.found = nil } }
            else if let a = model.now.asking.first { Name(who: Person(code: a.code, name: a.name), asking: true, touched: a.touched) { _ in finish() } cancel: { Task { await model.act { try $0.turnDown(code: a.code) } } }.id(a.code) }
            else if way == .mine { code } else if way == .scan || model.highRisk { scan } else { Together { way = .scan } }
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
        .onChange(of: model.now.together) { _, n in if let n { model.say("You and \(n) have added each other."); finish() } }
        .onAppear { if model.highRisk { way = .scan } }
        #if DEBUG
        .onAppear { if ["mycode", "asked"].contains(UserDefaults.standard.string(forKey: "demo")) { way = .mine } }
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "scan" { way = .scan } }
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "found" { found = Person(code: "x", name: "Liz") } }
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "met" { way = .mine; Task { try? await Task.sleep(for: .seconds(2)); cheer() } } }
        #endif
    }

    /// They're added. Not in high-risk mode, where a buzz should only ever mean danger.
    private func cheer() {
        guard !model.highRisk else { return }
        withAnimation(.spring(duration: 0.35, bounce: 0.4)) { cheering = true }
        Task { try? await Task.sleep(for: .seconds(1.3)); withAnimation { cheering = false } }
    }

    private func scanned(_ a: Added) {
        found = nil
        switch a {
        case .asked: finish()
        case .scanBack: way = .mine; cheer()
        case .elsewhere: dismiss()
        }
    }
    /// Both are done, unless someone else is waiting.
    private func finish() {
        cheer()
        Task { try? await Task.sleep(for: .seconds(model.highRisk ? 0 : 1.3)); if model.now.asking.isEmpty && found == nil { dismiss() } }
    }

    private var scan: some View {
        VStack(spacing: 16) {
            Lens { t in
                switch readQr(text: t) {
                case .person(let c, let n, let t): if c == model.now.myCode { model.say("That's your own code.") } else { found = Person(code: c, name: n, ticket: t) }
                case .crowd: model.say("That's a crowd invitation. Tap the menu at the top, then Start or join \(model.now.crowd == nil ? "a crowd" : "another crowd").")
                case .other: model.say("That isn't a Crowdhum code.")
                }
            }
            .clipShape(.rect(cornerRadius: 20))
            Text("Scan the code on their phone or laptop").foregroundStyle(Color.quiet)
            ForEach(model.now.nearby.prefix(2), id: \.self) { c in
                VStack(alignment: .leading, spacing: 8) {
                    Text("Shown nearby. Does every letter match their screen?").font(.subheadline.weight(.semibold))
                    Text(spaced(c)).font(.callout.monospaced())
                    Button("It matches") { found = Person(code: c, name: "") }.buttonStyle(Small())
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(.horizontal, 16).padding(.bottom, 24)
    }

    private var code: some View {
        ScrollView {
            VStack(spacing: 20) {
                if !model.highRisk { MyName().padding(.horizontal, 16).background(Color.panel, in: .rect(cornerRadius: 14)) }
                if let card { QR(text: card).frame(maxWidth: 300) } else { ProgressView().frame(width: 300, height: 300) }
                Text(model.highRisk ? "Let them scan this, face to face" : "Let them scan this, face to face. Then you tap Add too.").foregroundStyle(Color.quiet).multilineTextAlignment(.center)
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
        // A new secret now and then, and at once when the name changes.
        .task(id: "\(model.now.myName) \(model.highRisk)") {
            let plain = personQr(code: model.now.myCode)
            while !Task.isCancelled {
                card = model.highRisk ? plain : await model.act { try $0.myQr() } ?? plain
                try? await Task.sleep(for: .seconds(300))
            }
        }
    }
}

/// Two phones held next to each other, both on this screen. People compare the pictures, as anyone near could be at the other end.
private struct Together: View {
    @Environment(Model.self) private var model
    @Environment(\.scenePhase) private var phase
    @Environment(\.accessibilityReduceMotion) private var reduce
    let scan: () -> Void
    @State private var slow = false
    var body: some View {
        ScrollView {
            VStack(spacing: 24) {
                if model.now.touching.isEmpty {
                    Image(systemName: "iphone.gen3.radiowaves.left.and.right").font(.system(size: 84)).foregroundStyle(Color.sky).symbolEffect(.variableColor.iterative, isActive: !reduce).padding(.top, 40).accessibilityHidden(true)
                    Text("Hold your phones together").font(.title2.bold())
                    Text("Both of you open this screen. Then the same three pictures show up on both phones.").foregroundStyle(Color.quiet).multilineTextAlignment(.center)
                    MyName().padding(.horizontal, 16).background(Color.panel, in: .rect(cornerRadius: 14))
                    if slow {
                        Text("Nothing yet? Check that Bluetooth is on and you're both in the same crowd. Or scan a code instead.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
                        Button("Scan a code", action: scan).buttonStyle(Small())
                    }
                } else {
                    Text(model.now.touching.count == 1 ? "Same pictures on both phones?" : "Which pictures are on their phone?").font(.title2.bold()).multilineTextAlignment(.center)
                    ForEach(model.now.touching, id: \.id) { t in
                        VStack(spacing: 16) {
                            HStack(spacing: 18) { ForEach(Array(t.pictures.enumerated()), id: \.offset) { Text($1).font(.system(size: 68)) } }.frame(maxWidth: .infinity)
                            if t.waiting { HStack(spacing: 10) { ProgressView(); Text("Now they tap Same too").foregroundStyle(Color.quiet) }.frame(minHeight: 52) }
                            else {
                                Button("Same") { answer(t, true) }.buttonStyle(Big())
                                Button("Different") { answer(t, false) }.frame(maxWidth: .infinity, minHeight: 44)
                            }
                        }
                        .padding(20).background(Color.panel, in: .rect(cornerRadius: 20))
                    }
                    Text("Look at their screen before you tap. Anyone nearby could be meeting someone too.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
                }
            }
            .padding(.horizontal, 24).padding(.bottom, 80).frame(maxWidth: .infinity)
        }
        .onAppear { look(true) }
        .onDisappear { look(false) }
        // The name is part of what we promise them, so start over.
        .onChange(of: model.now.myName) { look(true) }
        .onChange(of: phase) { _, p in if p == .active { look(true) } else if p == .background { look(false) } }
        .task { try? await Task.sleep(for: .seconds(12)); slow = true }
    }
    private func look(_ on: Bool) { Task { await model.act { try $0.touch(on: on) } } }
    private func answer(_ t: Touching, _ same: Bool) { Task { await model.act { try $0.same(id: t.id, same: same) } } }
}

/// Someone whose code we have.
private struct Person { let code: String, name: String; var ticket: String? }

/// What we call ourselves. Goes into our code and nowhere else.
struct MyName: View {
    @Environment(Model.self) private var model
    @State private var name = ""
    @FocusState private var typing: Bool
    private var new: Bool { name.trimmingCharacters(in: .whitespacesAndNewlines) != model.now.myName }
    var body: some View {
        HStack {
            TextField("Your name, so they needn't type it", text: $name).autocorrectionDisabled().textContentType(.givenName).focused($typing).submitLabel(.done).onSubmit(save)
            if new { Button("Save", action: save).buttonStyle(Small()) }
        }
        .frame(minHeight: 52)
        .onChange(of: model.now.myName, initial: true) { _, n in name = n }
    }
    private func save() {
        typing = false
        let n = name
        if new { Task { await model.act { try $0.setName(name: n) } } }
    }
}

private struct Name: View {
    @Environment(Model.self) private var model
    let who: Person
    /// They scanned us, rather than we them.
    let asking: Bool
    /// Not by scanning: both said the pictures are the same.
    var touched = false
    let done: (Added) -> Void, cancel: () -> Void
    @State private var name = ""
    @State private var twice = false
    @FocusState private var typing: Bool
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(touched ? (who.name.isEmpty ? "What will you call them?" : "Add \(who.name)?") : asking ? "\(who.name.isEmpty ? "Someone" : who.name) scanned your code" : who.name.isEmpty ? "What will you call them?" : "Add \(who.name)?").font(.title2.bold())
            if asking && !touched { Text("Only add them if you just saw them scan it.").foregroundStyle(Color.quiet) }
            TextField("Nickname, only you see it", text: $name).autocorrectionDisabled().focused($typing).onSubmit { save() }
                .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
            Button("Add them") { save() }.buttonStyle(Big()).disabled(name.isEmpty)
            Button(asking ? "Don't add them" : "Cancel", action: cancel).frame(maxWidth: .infinity, minHeight: 44)
            Spacer()
        }
        // With a name filled in, one tap is enough.
        .padding(20).onAppear { name = who.name; typing = who.name.isEmpty }
        // One person must never count as two, or they could confirm a warning alone.
        .confirmationDialog("You already know someone called \(name). Is this the same person? They get a new code when they erase Crowdhum, or when it closes without a lock in high-risk mode.", isPresented: $twice, titleVisibility: .visible) {
            Button("Same person, new code") { save(again: true) }
            Button("Someone else, I'll pick another name") { typing = true }
        }
    }
    private func save(again: Bool = false) {
        let (c, n, ticket, back) = (who.code, name, who.ticket, !model.highRisk)
        let same = n.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !again, model.now.contacts.contains(where: { $0.name.lowercased() == same && $0.code != c }) { twice = true; return }
        Task {
            if asking {
                if await model.act({ again ? try $0.meetAgain(code: c, name: n) : try $0.meet(code: c, name: n) }) != nil { model.say("You and \(n) have added each other."); done(.asked) }
            } else if let got = await model.act({ try $0.meetScanned(code: c, name: n, again: again, ticket: ticket, back: back) }) {
                let text = switch got {
                case .asked: "\(n) is added. Now they tap Add on their phone."
                case .scanBack: "\(n) is added. Now let them scan yours."
                case .elsewhere: "\(n) is added, but you're in different crowds. Join the same one to reach each other."
                }
                model.say(text)
                done(got)
            }
        }
    }
}

struct Invite: View {
    @Environment(Model.self) private var model
    @State private var name = ""
    /// The one this was opened for: a tapped notice can switch crowds meanwhile.
    @State private var of: String?
    var body: some View {
        let crowd = of ?? model.now.crowd ?? ""
        ScrollView {
            VStack(spacing: 20) {
                TextField("Name this crowd, e.g. Family", text: $name).multilineTextAlignment(.center).font(.title3.weight(.semibold)).submitLabel(.done).onSubmit(save)
                    .padding(14).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                QR(text: crowdQr(code: crowd, name: name.trimmingCharacters(in: .whitespaces))).frame(maxWidth: 280)
                Text(crowd).font(.title3.monospaced().bold()).multilineTextAlignment(.center)
                Text("Anyone with this code can see who is nearby. Only show it to people you'd bring along.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
            }
            .padding(24).padding(.top, 16)
        }
        .scrollDismissesKeyboard(.interactively).foregroundStyle(Color.paper).background(Color.ink)
        .onAppear { of = model.now.crowd; if !model.now.crowdName.hasPrefix("Crowd ") { name = model.now.crowdName } }
        .onDisappear(perform: save)
    }
    private func save() {
        let n = name.trimmingCharacters(in: .whitespaces)
        if of == model.now.crowd, n != model.now.crowdName, !(n.isEmpty && model.now.crowdName.hasPrefix("Crowd ")) { Task { await model.act { try $0.nameCrowd(name: n) } } }
    }
}

/// One more crowd, without closing the app.
struct OwnCrowd: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var scanning = false
    @State private var busy = false
    /// Just started, so now it's time to invite people.
    @State private var started = false
    var body: some View {
        if started { Invite() } else {
            NavigationStack {
                ScrollView {
                    VStack(spacing: 14) {
                        Text(model.highRisk ? "You'll leave the crowd you're in. The people you've met stay on your list, but you can only reach each other once they join the same crowd." : "You stay in the crowds you're in, up to three. Switch at the top of the screen. What you send goes only to the one you picked.").foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 8)
                        Button("Start a new crowd") { go(newCrowdCode()) { started = true } }.buttonStyle(Big(fill: .sky, text: .onSky))
                        Text("Or join one").font(.headline).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 20)
                        // In high-risk mode there's no public chat.
                        if !model.highRisk, !model.now.crowds.contains(where: { $0.code == nil }) { Button("People nearby") { go(nil) { model.nearby = true; dismiss() } }.buttonStyle(Big(fill: .raised, text: .paper)) }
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
                .navigationTitle(model.now.crowds.count > 1 || model.now.crowd != nil ? "Another crowd" : "Your own crowd").navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) } }
            }
            .interactiveDismissDisabled(busy)
            .sheet(isPresented: $scanning) {
                Scanner(title: "Scan the invitation") { if case .crowd(let c, let n) = $0 { scanning = false; join(c, n); return true }; return false }
            }
        }
    }
    private func join(_ c: String, _ name: String = "") { go(c, name) { dismiss(); model.say("You're in. The people you've met can reach you here once they join too.") } }
    private func go(_ c: String?, _ name: String = "", then: @escaping () -> Void) {
        busy = true
        Task { let ok = await model.join(c, name: name); busy = false; if ok { then() } }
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
