import SwiftUI

struct Welcome: View {
    @Environment(Model.self) private var model
    @State private var joining = false
    @State private var scanning = false
    @State private var code = ""
    @State private var need = 3

    var body: some View { if model.introduced { choices } else { Intro() } }
    private var choices: some View {
        ScrollView {
            VStack(spacing: 14) {
                HStack(spacing: 14) { Flock().frame(width: 64, height: 64); Text("Crowdhum").font(.system(size: 44, weight: .bold)).tracking(-1.5).accessibilityAddTraits(.isHeader) }.frame(maxWidth: .infinity, alignment: .leading).padding(.top, 60)
                Text("Chat and warnings without internet.").font(.title3).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 36)
                if joining {
                    TextField("Crowd code", text: $code).textInputAutocapitalization(.characters).autocorrectionDisabled().font(.title3.monospaced())
                        .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    Button("Join") { go(code) }.buttonStyle(Big()).disabled(code.isEmpty)
                    Button("Scan an invitation") { scanning = true }.buttonStyle(Big(fill: .raised, text: .paper))
                    Button("Go back") { joining = false; code = "" }.frame(minHeight: 44)
                } else {
                    // In high-risk mode there's no public chat, and a crowd with a code is safer.
                    if !model.highRisk {
                        Button { go(nil) } label: { Label("Chat with people nearby", systemImage: "globe").font(.title3.bold()).padding(.vertical, 8) }.buttonStyle(Big(fill: .sky, text: .onSky))
                        Text("Anyone nearby can read what you write.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(.bottom, 22)
                    }
                    Button("Join with a crowd code") { joining = true }.buttonStyle(model.highRisk ? Big() : Big(fill: .raised, text: .paper))
                    Button("Start a new crowd") { go(newCrowdCode()) }.buttonStyle(Big(fill: .raised, text: .paper))
                    if model.highRisk { Button("Open crowd, visible to anyone with Crowdhum") { go(nil) }.font(.subheadline).frame(minHeight: 44) }
                    Stepper(value: $need, in: 2...6) {
                        VStack(alignment: .leading) { Text("\(need) people to confirm a warning") }
                    }
                    .padding(.top, 20)
                }
                Text("Still being tested. Don't rely on it in danger.").font(.footnote).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
            }
            .padding(24)
        }
        // Not above the keyboard.
        .safeAreaInset(edge: .bottom) { if !joining { Text(verbatim: "© \(year) The Patrick Project").font(.caption).foregroundStyle(Color.quiet).frame(maxWidth: .infinity).padding(.vertical, 8).background(Color.ink) } }
        .disabled(model.starting)
        .overlay { if model.starting { ProgressView().controlSize(.large) } }
        .sheet(isPresented: $scanning) {
            Scanner(title: "Scan the invitation") { if case .crowd(let c) = $0 { scanning = false; go(c); return true }; return false }
        }
    }
    /// Not the phone's own calendar, which may count years differently.
    private var year: Int { Calendar(identifier: .gregorian).component(.year, from: .now) }
    private func go(_ crowd: String?) { Task { await model.start(crowd: crowd, need: need) } }
}

/// Once, before anything else: what to expect of it.
struct Intro: View {
    @Environment(Model.self) private var model
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                Flock().frame(width: 72, height: 72).accessibilityHidden(true)
                Text("How Crowdhum works").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                point("dot.radiowaves.left.and.right", "Phone to phone", "Works over Bluetooth and Wi-Fi. Messages need no internet or account.")
                point("person.2.fill", "Only people nearby", "Everyone needs Crowdhum open. Phones in between pass messages on, so a crowd reaches further.")
                point("exclamationmark.triangle.fill", "Warnings need backing", "One person can be wrong. A warning is confirmed once several people say they see it.")
            }
            .padding(24).padding(.top, 24)
        }
        .safeAreaInset(edge: .bottom) { Button("Got it") { withAnimation { model.introduced = true } }.buttonStyle(Big(fill: .sky, text: .onSky)).padding(24).background(Color.ink) }
    }
    private func point(_ icon: String, _ title: String, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 16) {
            Image(systemName: icon).font(.title2).foregroundStyle(Color.sky).frame(width: 36).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) { Text(title).font(.headline); Text(text).foregroundStyle(Color.quiet) }
        }
        .accessibilityElement(children: .combine)
    }
}

struct LockScreen: View {
    @Environment(Model.self) private var model
    @State private var pass = ""
    @State private var trying = false
    /// Asked by itself once, not again each time Face ID is turned down.
    @State private var asked = false
    @Environment(\.scenePhase) private var phase
    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                Flock().frame(width: 100, height: 100).padding(.top, 40)
                Text("Locked").font(.largeTitle.bold())
                if model.phoneLocked {
                    Button("Unlock with \(Safe.phoneLock ?? "your passcode")", action: phone).buttonStyle(Big()).disabled(trying).overlay { if trying { ProgressView() } }.padding(.top, 20)
                } else {
                SecureField("Passphrase", text: $pass).padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    .onSubmit(open).padding(.top, 20)
                Text(model.now.triesLeft == 1 ? "One more wrong try wipes everything" : "\(model.now.triesLeft) wrong tries wipe everything").font(.footnote).foregroundStyle(Color.quiet)
                Button("Unlock", action: open).buttonStyle(Big()).disabled(pass.isEmpty || trying).overlay { if trying { ProgressView() } }
                }
                HoldToWipe().padding(.top, 30)
            }
            .padding(24)
        }
        .onAppear { if model.waiting { byItself() } }
        .onChange(of: phase) { _, p in if p == .background { asked = false } else { byItself() } }
    }
    private func byItself() {
        // Held up to your face by someone else, it shouldn't just open.
        guard phase == .active, model.phoneLocked, !model.highRisk, !asked, !trying else { return }
        phone()
    }
    private func phone() {
        (asked, trying) = (true, true)
        Task { await model.unlockWithPhone(); trying = false }
    }
    private func open() {
        let p = pass
        pass = ""
        trying = true
        Task { await model.unlock(p); trying = false }
    }
}
