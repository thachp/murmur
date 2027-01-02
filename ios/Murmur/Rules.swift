import SwiftUI

/// Who makes this, and how to reach them.
enum Us {
    static let mail = "hello@crowdhum.dev"
    /// Pages on our website.
    static let papers = [("Terms of use", URL(string: "https://crowdhum.dev/terms")!), ("Privacy policy", URL(string: "https://crowdhum.dev/privacy")!), ("Child safety", URL(string: "https://crowdhum.dev/child-safety")!)]
}

/// They open in the browser.
struct Papers: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Us.papers, id: \.0) { name, page in
                Link(destination: page) { HStack(spacing: 6) { Text(name); Image(systemName: "arrow.up.right").font(.footnote).accessibilityHidden(true) }.frame(minHeight: 44) }.accessibilityHint("Opens in your browser")
            }
        }
        .foregroundStyle(Color.sky)
    }
}

/// What everyone agrees to, once, before using it. Also under About.
struct Rules: View {
    /// None: just to read.
    var agree: (() -> Void)?
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                if agree != nil { Text("Before you start").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader).padding(.top, 24) }
                Text(agree == nil ? "Everyone who uses Crowdhum agrees to these." : "Crowdhum connects you with people around you. These rules are for everyone.").foregroundStyle(Color.quiet)
                rule("heart.fill", "Be decent", "No threats, hate, harassment or sexual content. There's no tolerance for abuse.")
                rule("checkmark.seal.fill", "Tell the truth", "Never send a warning or a call for help that you know is false.")
                rule("person.fill.checkmark", "Respect others", "Don't follow anyone who doesn't want it, and don't share their photos or details without asking.")
                rule("phone.fill", "In an emergency, call for help", "Crowdhum doesn't reach police, fire or medical services.")
                rule("person.2.fill", "You're 13 or older", "If you aren't an adult yet, ask a parent first.")
                Text("You can hide and report anyone who breaks these rules. Messages go straight from phone to phone, so the makers of Crowdhum can't see them, check them or delete them.").font(.subheadline).foregroundStyle(Color.quiet)
                Papers()
            }
            .padding(24)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity).foregroundStyle(Color.paper).background(Color.ink)
        .safeAreaInset(edge: .bottom) { if let agree { Button("I agree", action: agree).buttonStyle(Big(fill: .sky, text: .onSky)).padding(.horizontal, 24).padding(.vertical, 12).background(Color.ink) } }
    }
    private func rule(_ icon: String, _ title: String, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 16) {
            Image(systemName: icon).font(.title2).foregroundStyle(Color.sky).frame(width: 36).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) { Text(title).font(.headline); Text(text).foregroundStyle(Color.quiet) }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Something someone wrote or shared, to tell the makers about.
struct Report: Identifiable {
    /// "message", "pin", "comment" or "warning".
    let what: String
    let from: String, text: String, at: UInt64
    /// Stops showing things from whoever it was, or only this if it's a warning: strangers' can't be told apart. None for people we've met: they can be removed.
    var hide: (() async -> Void)?
    var id: String { "\(what) \(from) \(at)" }
}
private struct Reporting: ViewModifier {
    @Environment(Model.self) private var model
    @Binding var report: Report?
    func body(content: Content) -> some View {
        content.confirmationDialog("What's wrong with it?", isPresented: .init { report != nil } set: { if !$0 { report = nil } }, titleVisibility: .visible, presenting: report) { r in
            ForEach(["Hate or threats", "Sexual content", "Private details or photos of someone", "Spam or a lie", "Something else"], id: \.self) { why in Button(why) { send(r, why) } }
        } message: { r in
            Text("This opens an email to the makers of Crowdhum with this \(r.what) in it. They only get it if you send it, and then they see your email address. " + (r.hide == nil ? "To stop hearing from \(r.from), remove them under People." : r.what == "warning" ? "This warning is hidden right away. Strangers' warnings carry no name, so the same person's others can still show." : "\(r.from) is hidden right away."))
        }
    }
    private func send(_ r: Report, _ why: String) {
        let text = "Reason: \(why)\nWhat: a \(r.what) from \(r.hide == nil ? "someone I've met" : isStranger(r.from) ? "someone I haven't met" : r.from)\nWhen: \(Date(timeIntervalSince1970: TimeInterval(r.at)).formatted(.iso8601))\nText: \(r.text.isEmpty ? "(none)" : r.text)\n\nAnything to add, such as what a photo shows:\n"
        var u = URLComponents()
        (u.scheme, u.path) = ("mailto", Us.mail)
        u.queryItems = [.init(name: "subject", value: "Crowdhum report: \(why)"), .init(name: "body", value: text)]
        Task {
            await r.hide?()
            guard let url = u.url, await UIApplication.shared.open(url) else {
                UIPasteboard.general.string = text
                return model.say("No email app here. The report is copied, so you can send it to \(Us.mail) yourself.")
            }
        }
    }
}
extension View { func reporting(_ r: Binding<Report?>) -> some View { modifier(Reporting(report: r)) } }
