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
                HStack(spacing: 14) { Flock().frame(width: 64, height: 64); Text("murmur").font(.system(size: 44, weight: .bold)).tracking(-1.5).accessibilityAddTraits(.isHeader) }.frame(maxWidth: .infinity, alignment: .leading).padding(.top, 60)
                Text("Warnings and messages, phone to phone, without internet.").font(.title3).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 36)
                if joining {
                    TextField("Crowd code", text: $code).textInputAutocapitalization(.characters).autocorrectionDisabled().font(.title3.monospaced())
                        .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    Button("Join") { go(code) }.buttonStyle(Big()).disabled(code.isEmpty)
                    Button("Scan an invitation") { scanning = true }.buttonStyle(Big(fill: .raised, text: .paper))
                    Button("Go back") { joining = false; code = "" }.frame(minHeight: 44)
                } else {
                    Button("Join with a crowd code") { joining = true }.buttonStyle(Big())
                    Button("Start a new crowd") { go(newCrowdCode()) }.buttonStyle(Big(fill: .raised, text: .paper))
                    Button("Open crowd, visible to anyone with murmur") { go(nil) }.font(.subheadline).frame(minHeight: 44)
                    Stepper(value: $need, in: 2...6) {
                        VStack(alignment: .leading) { Text("\(need) people to confirm a warning") }
                    }
                    .padding(.top, 20)
                }
                Text("Early prototype. Don't rely on it in real danger yet.").font(.footnote).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
            }
            .padding(24)
        }
        .disabled(model.starting)
        .overlay { if model.starting { ProgressView().controlSize(.large) } }
        .sheet(isPresented: $scanning) {
            Scanner(title: "Scan the invitation") { if case .crowd(let c) = $0 { scanning = false; go(c); return true }; return false }
        }
    }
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
                Text("Still passing messages on for others").multilineTextAlignment(.center).foregroundStyle(Color.quiet)
                SecureField("Passphrase", text: $pass).padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    .onSubmit(open).padding(.top, 20)
                Text(model.now.triesLeft == 1 ? "One more wrong try wipes everything" : "\(model.now.triesLeft) wrong tries wipe everything").font(.footnote).foregroundStyle(Color.quiet)
                Button("Unlock", action: open).buttonStyle(Big()).disabled(pass.isEmpty || trying)
                HoldToWipe().padding(.top, 30)
            }
            .padding(24)
        }
    }
    private func open() {
        let p = pass
        pass = ""
        trying = true
        Task {
            let got = await model.act { $0.unlock(pass: p) }
            trying = false
            switch got {
            case .wrong(let left): model.say("Wrong. After \(left) more, everything is wiped.")
            case .wiped: model.wipe()
            default: break
            }
        }
    }
}
