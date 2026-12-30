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
                Flock().frame(width: 150, height: 150).padding(.top, 40)
                Text("murmur").font(.system(size: 44, weight: .bold)).tracking(-1.5).accessibilityAddTraits(.isHeader)
                Text("Warnings and messages, phone to phone. No internet needed.").multilineTextAlignment(.center).foregroundStyle(Color.quiet).padding(.bottom, 20)
                if joining {
                    TextField("Crowd code", text: $code).textInputAutocapitalization(.characters).autocorrectionDisabled().font(.title3.monospaced())
                        .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    Button("Join") { go(code) }.buttonStyle(Big()).disabled(code.isEmpty)
                    Button("Scan an invitation") { scanning = true }.buttonStyle(Big(fill: .raised, text: .paper))
                    Button("Go back") { joining = false; code = "" }.frame(minHeight: 44)
                } else {
                    Button("Join with a crowd code") { joining = true }.buttonStyle(Big())
                    Button("Start a new crowd") { go(newCrowdCode()) }.buttonStyle(Big(fill: .raised, text: .paper))
                    Button("Use the open crowd") { go(nil) }.frame(minHeight: 44)
                    Text("In the open crowd, anyone with murmur can see that you're here.").font(.footnote).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
                    Stepper(value: $need, in: 2...6) {
                        VStack(alignment: .leading) { Text("\(need) people to confirm"); Text("How many people you've met must back a warning or plan").font(.footnote).foregroundStyle(Color.quiet) }
                    }
                    .padding(16).background(Color.panel, in: .rect(cornerRadius: 14)).padding(.top, 12)
                }
                Text("No account, no phone number, no name. This is an early prototype. Don't rely on it for real danger yet.").font(.footnote).foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(.top, 8)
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
                Text("Your messages, contacts and keys are encrypted. This phone still passes messages on for others.").multilineTextAlignment(.center).foregroundStyle(Color.quiet)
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
