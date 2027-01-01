import SwiftUI

struct Welcome: View {
    @Environment(Model.self) private var model
    @State private var joining = false
    @State private var scanning = false
    @State private var code = ""
    @State private var need = 3

    var body: some View { if model.introduced { choices } else { Intro(last: "Get started") { withAnimation { model.introduced = true } } } }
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
                        Text("No code needed. Public chat is off until you turn it on.").font(.subheadline).foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(.bottom, 22)
                    }
                    Button("Join with a crowd code") { joining = true }.buttonStyle(model.highRisk ? Big() : Big(fill: .raised, text: .paper))
                    Button("Start a new crowd") { go(newCrowdCode()) }.buttonStyle(Big(fill: .raised, text: .paper))
                    if model.highRisk { Button("Open crowd, visible to anyone with Crowdhum") { go(nil) }.font(.subheadline).frame(minHeight: 44) }
                    if !model.highRisk { Button("Try it alone, with pretend friends") { Task { await model.tryAlone() } }.foregroundStyle(Color.sky).frame(minHeight: 44) }
                    Stepper(value: $need, in: 2...6) {
                        VStack(alignment: .leading) { Text("\(need) people to confirm a warning") }
                    }
                    .padding(.top, 20)
                }
                Text("Still being tested. Don't rely on it in an emergency.").font(.footnote).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
            }
            .padding(24)
        }
        // Not above the keyboard.
        .safeAreaInset(edge: .bottom) { if !joining { Text(verbatim: "© \(year), A Patrick Project").font(.caption).foregroundStyle(Color.quiet).frame(maxWidth: .infinity).padding(.vertical, 8).background(Color.ink) } }
        .disabled(model.starting)
        .overlay { if model.starting { ProgressView().controlSize(.large) } }
        .sheet(isPresented: $scanning) {
            Scanner(title: "Scan the invitation") { if case .crowd(let c, let n) = $0 { scanning = false; go(c, n); return true }; return false }
        }
    }
    /// Not the phone's own calendar, which may count years differently.
    private var year: Int { Calendar(identifier: .gregorian).component(.year, from: .now) }
    private func go(_ crowd: String?, _ name: String = "") { Task { await model.start(crowd: crowd, name: name, need: need) } }
}

/// Once, before anything else, and again from the menu: what it's for, in four slides.
struct Intro: View {
    /// On the button that ends it.
    let last: String
    let done: () -> Void
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var page = UserDefaults.standard.integer(forKey: "slide")
    private let end = 3
    var body: some View {
        TabView(selection: $page) {
            slide("Together, even without a network", "Crowdhum links phones directly, over Bluetooth and Wi-Fi. No internet, no account.") {
                Flock().frame(width: 132, height: 132).accessibilityHidden(true)
            } below: {
                LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
                    place("music.mic", "Festivals, concerts"); place("sportscourt.fill", "Stadiums"); place("mountain.2.fill", "Hikes, ski trips")
                    place("ferry.fill", "Cruises"); place("cart.fill", "Big stores"); place("bolt.slash.fill", "Power cuts, storms")
                }
            }.tag(0)
            slide("Find your people", "When the signal is jammed and nobody gets your texts.") { big("location.north.fill", .sky) } below: {
                point("bubble.left.fill", "Chat with your group", "Words, voice messages, photos and 5-second videos. Hold your phones together once to add each other.")
                point("location.north.line.fill", "Find a friend", "An arrow points the way, once they say yes.")
                point("car.fill", "Find your car", "Save where you parked, and share it.")
            }.tag(1)
            slide("Look out for each other", "What people near you see, on your map.") { big("exclamationmark.triangle.fill", .amber) } below: {
                point("exclamationmark.triangle.fill", "Warn people nearby", "One person can be wrong, so a warning is confirmed once several people say they see it.")
                point("flag.fill", "Agree on a meeting place", "Propose a plan, and see who backs it.")
            }.tag(2)
            slide("Pick your crowd", "You can be in up to three at once.") { big("person.3.fill", .mint) } below: {
                point("globe", "People nearby", "Anyone around with Crowdhum. Public chat with them is off until you turn it on.")
                point("person.badge.plus", "Your own crowd", "Family, friends or a club. Only people you invite.")
                point("dot.radiowaves.left.and.right", "Keep Crowdhum open", "Phones in between pass messages on, so the more there are, the further you reach.")
            }.tag(3)
        }
        .tabViewStyle(.page(indexDisplayMode: .never))
        .safeAreaInset(edge: .top) { HStack { Spacer(); if page < end { Button("Skip", action: done).foregroundStyle(Color.quiet).frame(minWidth: 60, minHeight: 44) } }.frame(height: 44).padding(.horizontal, 16) }
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 18) {
                HStack(spacing: 8) { ForEach(0...end, id: \.self) { i in Capsule().fill(i == page ? Color.sky : .edge).frame(width: i == page ? 24 : 8, height: 8) } }
                    .animation(still ? nil : .snappy, value: page).accessibilityElement().accessibilityLabel("Slide \(page + 1) of \(end + 1)")
                Button(page < end ? "Next" : last) { if page < end { withAnimation(still ? nil : .default) { page += 1 } } else { done() } }.buttonStyle(Big(fill: .sky, text: .onSky))
            }
            .padding(.horizontal, 24).padding(.bottom, 16).padding(.top, 8).background(Color.ink)
        }
    }
    private func slide(_ title: String, _ text: String, @ViewBuilder picture: () -> some View, @ViewBuilder below: () -> some View) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                picture().frame(maxWidth: .infinity).frame(height: 150)
                VStack(alignment: .leading, spacing: 8) { Text(title).font(.largeTitle.bold()).accessibilityAddTraits(.isHeader); Text(text).font(.title3).foregroundStyle(Color.quiet) }
                below()
            }
            .padding(.horizontal, 24).padding(.bottom, 16)
        }
        .scrollBounceBehavior(.basedOnSize)
    }
    private func big(_ icon: String, _ colour: Color) -> some View {
        Image(systemName: icon).font(.system(size: 56, weight: .semibold)).foregroundStyle(colour).frame(width: 132, height: 132).background(Color.raised, in: .circle).accessibilityHidden(true)
    }
    private func place(_ icon: String, _ name: String) -> some View {
        HStack(spacing: 10) { Image(systemName: icon).foregroundStyle(Color.sky).frame(width: 26).accessibilityHidden(true); Text(name).font(.subheadline.weight(.semibold)); Spacer(minLength: 0) }
            .padding(.horizontal, 12).frame(maxWidth: .infinity, minHeight: 52).background(Color.panel, in: .rect(cornerRadius: 14))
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
