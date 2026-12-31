import SwiftUI

struct Welcome: View {
    @Environment(Model.self) private var model
    @State private var joining = false
    @State private var scanning = false
    @State private var code = ""
    @State private var need = 3

    var body: some View {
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

struct LockScreen: View {
    @Environment(Model.self) private var model
    @State private var pass = ""
    @State private var trying = false
    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                Flock().frame(width: 100, height: 100).padding(.top, 40)
                Text("Locked").font(.largeTitle.bold())
                SecureField("Passphrase", text: $pass).padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    .onSubmit(open).padding(.top, 20)
                Text(model.now.triesLeft == 1 ? "One more wrong try wipes everything" : "\(model.now.triesLeft) wrong tries wipe everything").font(.footnote).foregroundStyle(Color.quiet)
                Button("Unlock", action: open).buttonStyle(Big()).disabled(pass.isEmpty || trying).overlay { if trying { ProgressView() } }
                HoldToWipe().padding(.top, 30)
            }
            .padding(24)
        }
    }
    private func open() {
        let p = pass
        pass = ""
        trying = true
        Task { await model.unlock(p); trying = false }
    }
}
