import SwiftUI

/// What can go wrong, and what to do about it.
struct Help: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    VStack(alignment: .leading, spacing: 10) { Text("What Crowdhum may use").font(.headline).accessibilityAddTraits(.isHeader); Permissions() }
                    tip("antenna.radiowaves.left.and.right", "Can't find each other", "Both phones need Bluetooth on, Crowdhum open on the screen, and the same crowd. Stand close together and give it up to a minute.")
                    tip("bubble.left.fill", "Messages don't arrive", "You may be out of range. A message waits for an hour, and arrives if they come near, or if phones in between can pass it on.")
                    tip("mic.fill", "Talk instead of typing", "In a chat, hold the microphone to send a voice message of up to \(talkSeconds()) seconds. Let go to send, or slide left to cancel. Tap it once to have your words written down instead.")
                    tip("bell.fill", "No alerts", "Check that Notifications is on, above. While Crowdhum is locked, nothing can alert you.")
                    tip("location.north.line.fill", "The arrow is off", "Step outside, hold the phone flat and turn around once. Indoors, the phone is often wrong about where it is.")
                    tip("hand.tap.fill", "Point at a place", "Hold a spot on the map to send a warning about it" + (model.highRisk ? "." : ", or to share something nice there."))
                    tip("light.max", "Signal with your screen", "Your whole screen lights up so people close by can see you. Nothing is sent, and it doesn't call for help.")
                    tip("map.fill", "The map is empty", "Streets need the internet once. After that they're saved on your phone.")
                    tip("battery.25percent", "Battery runs down", "Looking for phones nearby uses power. Turn off Keep the screen on in Settings, or close Crowdhum when you don't need it.")
                    Button("Check Bluetooth") { Task { await model.act { $0.status() } } }.buttonStyle(Big(fill: .raised, text: .paper))
                }
                .padding(24)
            }
            .foregroundStyle(Color.paper).background(Color.ink)
            .navigationTitle("Help").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
            // The usual place for it is behind this sheet.
            .safeAreaInset(edge: .bottom) {
                if let note = model.note { Text(note).font(.subheadline).padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Color.raised, in: .rect(cornerRadius: 14)).padding(12).onTapGesture { model.note = nil } }
            }
        }
    }
    private func tip(_ icon: String, _ title: String, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 16) {
            Image(systemName: icon).font(.title3).foregroundStyle(Color.sky).frame(width: 32).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) { Text(title).font(.headline); Text(text).foregroundStyle(Color.quiet) }
        }
        .accessibilityElement(children: .combine)
    }
}

struct About: View {
    #if DEBUG
    @State private var terms = UserDefaults.standard.string(forKey: "terms") != nil
    #endif
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    VStack(spacing: 6) {
                        Flock().frame(width: 100, height: 100).accessibilityHidden(true)
                        Text("Crowdhum").font(.largeTitle.bold())
                        Text("Version \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "")").foregroundStyle(Color.quiet)
                    }
                    .frame(maxWidth: .infinity).padding(.bottom, 14)
                    Text("Still being tested. Don't rely on it in an emergency.").fontWeight(.semibold).foregroundStyle(Color.amber)
                    Text("Your privacy").font(.headline).padding(.top, 10).accessibilityAddTraits(.isHeader)
                    Text("No account, no phone number, and no company in the middle. Phones talk to each other directly.").foregroundStyle(Color.quiet)
                    Text("What you write to people you've met is locked so that only they can read it, even when other phones pass it on.").foregroundStyle(Color.quiet)
                    Text("Public chat and warnings can be read by anyone in the crowd.").foregroundStyle(Color.quiet)
                    Text("Only maps come from the internet. The map server sees your internet address and which 20 km area you're in. Your network can tell it's a map for Crowdhum.").foregroundStyle(Color.quiet)
                    Text("Help and rules").font(.headline).padding(.top, 10).accessibilityAddTraits(.isHeader)
                    Text("To report someone, hold their message, or use the menu on a pin or warning. For anything else, write to us.").foregroundStyle(Color.quiet)
                    NavigationLink { Rules().navigationTitle("Rules") } label: { HStack { Text("Rules").fontWeight(.semibold); Spacer(); Image(systemName: "chevron.right").foregroundStyle(Color.quiet) }.padding(.horizontal, 16).frame(minHeight: 52).background(Color.panel, in: .rect(cornerRadius: 14)) }.buttonStyle(.plain)
                    Link(destination: URL(string: "mailto:" + Us.mail)!) { HStack { Text(Us.mail).fontWeight(.semibold); Spacer(); Image(systemName: "envelope").foregroundStyle(Color.quiet) }.padding(.horizontal, 16).frame(minHeight: 52).background(Color.panel, in: .rect(cornerRadius: 14)) }.foregroundStyle(Color.paper)
                    Papers()
                    Text("Made with").font(.headline).padding(.top, 10).accessibilityAddTraits(.isHeader)
                    Text("Streets: © OpenStreetMap contributors, from Protomaps, drawn with MapLibre. Voice typing: TinyASR and Silero.").foregroundStyle(Color.quiet)
                    NavigationLink { Licenses() } label: { HStack { Text("Licenses").fontWeight(.semibold); Spacer(); Image(systemName: "chevron.right").foregroundStyle(Color.quiet) }.padding(.horizontal, 16).frame(minHeight: 52).background(Color.panel, in: .rect(cornerRadius: 14)) }.buttonStyle(.plain)
                    Text(verbatim: "© \(Calendar(identifier: .gregorian).component(.year, from: .now)), A Patrick Project").font(.footnote).foregroundStyle(Color.quiet).frame(maxWidth: .infinity).padding(.top, 20)
                }
                .padding(24)
            }
            .foregroundStyle(Color.paper).background(Color.ink)
            .navigationTitle("About").navigationBarTitleDisplayMode(.inline)
            #if DEBUG
            .navigationDestination(isPresented: $terms) { Licenses() }
            #endif
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
        }
    }
}
