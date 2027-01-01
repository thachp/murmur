import SwiftUI

struct Chat: View {
    @Environment(Model.self) private var model
    @Environment(\.scenePhase) private var phase
    @Environment(\.accessibilityReduceMotion) private var reduce
    /// Everyone we've met, anyone in the crowd, or one person by their code.
    private enum To: Hashable { case met, anyone, one(String) }
    @State private var to = To.met
    /// Only messages with this hashtag.
    @State private var tag: String?
    /// The message being answered, by id.
    @State private var answering: String?
    @State private var text = ""
    /// About to be sent, to whoever is in front. Never kept for later.
    @State private var shot: Shot?
    /// A voice message that couldn't go.
    @State private var unsent: Said?
    /// Takes a moment for everyone nearby, which keeps spam down.
    @State private var posting = false
    /// What's typed stays with whom it was for, so it can't go to strangers by mistake.
    @State private var drafts: [To: String] = [:]
    @FocusState private var typing: Bool
    @State private var ear = Ear()
    /// Asking first, as it gives away exactly where we are.
    @State private var meeting = false
    /// One quick message is on its way, so a second tap doesn't send it twice.
    @State private var quick = false
    /// Where a message says to meet, with the arrow on screen.
    @State private var going: Place?

    let position: Position

    /// Messages, with warnings, plans and pins in between. Those are for everyone, so not in private chats.
    private enum Entry: Identifiable {
        case line(Line), alert(Alert), plan(Plan), pin(Pin)
        var id: String { switch self { case .line(let l): "l" + l.id; case .alert(let a): "a" + a.id; case .plan(let p): "p" + p.id; case .pin(let p): "n" + p.id } }
        var at: UInt64 { switch self { case .line(let l): l.at; case .alert(let a): a.at; case .plan(let p): p.at; case .pin(let p): p.at } }
    }
    /// How many of the newest show.
    @State private var most = 60
    private var person: Contact? { if case .one(let c) = to { model.now.contacts.first { $0.code == c } } else { nil } }
    private var said: [Line] { to == .anyone ? model.now.posts : model.now.chat.filter { $0.only == person?.name } }
    private var lines: [Entry] {
        if let tag { return said.filter { tags(in: $0.text).contains(tag) }.map(Entry.line) }
        var all = said.map(Entry.line)
        if to == .met {
            // A stranger's only once confirmed, or anyone could fill the chat.
            let met = Set(model.now.contacts.map(\.name))
            func ours(_ from: String, _ sure: Bool) -> Bool { sure || from.isEmpty || met.contains(from) }
            all += model.now.alerts.filter { ours($0.from, $0.sure) }.map(Entry.alert)
            all += model.now.plans.filter { ours($0.from, $0.sure) }.map(Entry.plan)
            // Strangers' stay on the map.
            all += model.pins.filter(\.met).map(Entry.pin)
        }
        return all.sorted { $0.at < $1.at }
    }
    /// Hashtags in use here, those from the most people first, so one person can't fill the row.
    private var tagged: [String] {
        var by: [String: (people: Set<String>, last: UInt64)] = [:]
        for l in said { for t in tags(in: l.text) { by[t, default: ([], 0)].people.insert(l.from); by[t]!.last = max(by[t]!.last, l.at) } }
        return by.sorted { ($0.value.people.count, $0.value.last, $0.key) > ($1.value.people.count, $1.value.last, $1.key) }.prefix(8).map(\.key)
    }

    var body: some View {
        let lines = lines, tagged = tagged, still = reduce || model.highRisk
        VStack(spacing: 0) {
            // The wipe button has to be easy to hit, so it isn't squeezed in next to the people.
            if model.highRisk { HStack { Spacer(); Modes(); HoldToWipe() }.padding(.horizontal, 20).padding(.top, 8) }
            HStack(alignment: .top, spacing: 0) {
                ScrollView(.horizontal) {
                    HStack(alignment: .top, spacing: 4) {
                        face("Everyone", icon: "person.3.fill", on: to == .met, new: to != .met && (model.now.unread.contains("") || model.newPin), spoken: "Everyone you've met") { go(.met) }
                        // Strangers could use it to send people into a trap, so not when that matters.
                        if model.publicOn, !model.highRisk { face("Public", icon: "globe", on: to == .anyone) { go(.anyone) } }
                        ForEach(model.now.contacts) { c in face(c.name, who: c, on: to == .one(c.code), new: to != .one(c.code) && model.now.unread.contains(c.code)) { go(.one(c.code)) } }
                    }
                    .padding(.leading, 8).padding(.trailing, 20)
                }
                .scrollIndicators(.hidden)
                // More people than fit fade out, rather than being cut off.
                .mask { HStack(spacing: 0) { Color.black; LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: 20) } }
                if !model.highRisk { Modes(plain: true).padding(.top, 4).padding(.horizontal, 8) }
            }
            .padding(.top, 8).padding(.bottom, 10)
            Divider()
            if !tagged.isEmpty || tag != nil {
                ScrollView(.horizontal) {
                    HStack(spacing: 4) {
                        if let tag, !tagged.contains(tag) { label(tag) }
                        ForEach(tagged, id: \.self) { label($0) }
                    }
                    .padding(.horizontal, 8)
                }
                .scrollIndicators(.hidden)
            }
            ScrollView {
                // Not a lazy one: with rows of such different heights that can come up blank, until someone scrolls.
                VStack(spacing: 12) {
                    if lines.isEmpty { Text(empty).foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(.top, 60).padding(.horizontal, 30) }
                    // With nobody met yet, strangers are who's left to talk to.
                    if lines.isEmpty, tag == nil, model.now.contacts.isEmpty, !model.publicOn, !model.highRisk { turnOn }
                    if lines.count > most { Button("Earlier messages") { most += 60 }.buttonStyle(Small()) }
                    ForEach(lines.suffix(most)) { e in
                        Group {
                            switch e {
                            case .line(let l): Bubble(line: l, hide: to == .anyone && !l.mine ? { Task { await model.act { try $0.hide(id: l.id) } } } : nil, answer: { answering = l.id; typing = true }, news: news(l), way: { going = l.place }) { tag = $0 }
                            case .alert(let a): AlertRow(a: a, away: a.square.flatMap(position.away)).contentShape(.rect).onTapGesture { model.tab = .around }
                            case .plan(let p): PlanLine(p: p).contentShape(.rect).onTapGesture { model.tab = .plans }
                            case .pin(let p): PinLine(p: p, away: position.away(p.square))
                            }
                        }
                        .transition(.offset(y: 40).combined(with: .opacity))
                    }
                }
                .padding(16)
                .animation(still ? nil : .spring(duration: 0.35, bounce: 0.2), value: lines.last?.id)
            }
            .defaultScrollAnchor(lines.isEmpty ? .top : .bottom)
            .scrollBounceBehavior(.always).scrollDismissesKeyboard(.interactively)
            // With few messages there's nothing to drag, and the tabs are hidden while typing.
            .contentShape(.rect).onTapGesture { typing = false }
            .simultaneousGesture(DragGesture(minimumDistance: 24).onChanged { if lines.isEmpty, $0.translation.height > 24 { typing = false } })
            // Another chat is another list, not lots of messages coming in.
            .id("\(to)\(tag ?? "")")
            if to == .anyone {
                HStack {
                    Label(model.now.crowd == nil ? "Anyone nearby can read and write here" : "Anyone in your crowd can read and write here", systemImage: "globe").foregroundStyle(Color.amber)
                    Spacer(minLength: 8)
                    Button("Turn off") { typing = false; model.publicOn = false }.foregroundStyle(Color.sky).frame(minHeight: 44).accessibilityLabel("Turn off Public")
                }
                .font(.footnote.weight(.semibold)).padding(.horizontal, 20)
            }
            // They aren't in this crowd right now, but in another one of ours.
            if let p = person, let c = model.now.crowds.first(where: { $0.id == p.elsewhere }) {
                HStack {
                    Text("\(p.name) is in \(c.name) now").font(.footnote.weight(.semibold)).foregroundStyle(Color.amber)
                    Spacer()
                    Button("Write there") { Task { await model.show(c, person: p.code) } }.font(.footnote.bold()).foregroundStyle(Color.sky).frame(minHeight: 44)
                }
                .padding(.horizontal, 20)
            }
            if let l = answered {
                HStack(spacing: 8) {
                    Quoted(q: Quote(from: l.from, mine: l.mine, text: l.photo?.name ?? l.text), ink: .paper, name: .sky)
                    Button { answering = nil } label: { Image(systemName: "xmark").font(.subheadline.bold()).foregroundStyle(Color.quiet).frame(width: 44, height: 44) }.buttonStyle(.plain).accessibilityLabel("Don't reply to this")
                }
                .padding(.leading, 20).padding(.trailing, 8).padding(.top, 8)
            }
            if let shot {
                HStack(spacing: 12) {
                    Image(uiImage: shot.image).resizable().scaledToFill().frame(width: 72, height: 72).clipShape(.rect(cornerRadius: 12))
                        .overlay { if shot.video { Image(systemName: "play.fill").foregroundStyle(Color.paper).frame(width: 32, height: 32).background(Color.raised.opacity(0.85), in: .circle) } }
                        .accessibilityLabel(shot.video ? "Video to send" : "Photo to send")
                    VStack(alignment: .leading, spacing: 2) {
                        Text(to == .met ? "For everyone you've met" : "Only for \(person?.name ?? "")")
                        if shot.cut { Text("Only the first \(videoSeconds()) seconds") }
                    }
                    .font(.subheadline).foregroundStyle(Color.quiet)
                    Spacer(minLength: 0)
                    Button { self.shot = nil } label: { Image(systemName: "xmark").font(.subheadline.bold()).foregroundStyle(Color.quiet).frame(width: 44, height: 44) }.buttonStyle(.plain).accessibilityLabel(shot.video ? "Don't send this video" : "Don't send this photo")
                }
                .padding(.leading, 20).padding(.trailing, 8).padding(.top, 8)
            }
            if let unsent, to != .anyone {
                HStack(spacing: 4) {
                    Label("Voice message not sent yet", systemImage: "mic.fill").font(.subheadline).foregroundStyle(Color.quiet)
                    Spacer(minLength: 0)
                    Button("Send again") { talk(unsent) }.font(.subheadline.bold()).foregroundStyle(Color.sky).frame(minHeight: 44)
                    Button { self.unsent = nil } label: { Image(systemName: "xmark").font(.subheadline.bold()).foregroundStyle(Color.quiet).frame(width: 44, height: 44) }.buttonStyle(.plain).accessibilityLabel("Don't send this voice message")
                }
                .padding(.leading, 20).padding(.trailing, 8).padding(.top, 8)
            }
            if to != .anyone, heard, !typing, text.isEmpty, shot == nil, unsent == nil, ear.doing == .nothing {
                ScrollView(.horizontal) {
                    HStack(spacing: 6) {
                        say("I'm OK", "checkmark") { quickly("I'm OK.") }
                        say("On my way", "figure.walk") { quickly("On my way.") }
                        // In high-risk mode a place never leaves the phone this easily.
                        if !model.highRisk { say("Meet back here", "mappin.and.ellipse") { meet() } }
                    }
                    .padding(.horizontal, 12)
                }
                .scrollIndicators(.hidden).disabled(quick).padding(.top, 8)
            }
            // Everything inside one box, so the words get the width. Once there's something to send, only the arrow is left.
            HStack(alignment: .bottom, spacing: 0) {
                if ear.doing == .nothing {
                    TextField(hint, text: $text, axis: .vertical)
                        // Off, so the phone doesn't learn words from here.
                        .autocorrectionDisabled().lineLimit(1...5).focused($typing).padding(.vertical, 12)
                } else {
                    HStack {
                        Text(ear.doing == .writing ? "Writing it down..." : ear.talking ? "\(ear.left) s left. Slide left to cancel" : "Listening, \(ear.left) seconds left").monospacedDigit().lineLimit(1).minimumScaleFactor(0.8)
                        Spacer(minLength: 0)
                        if ear.doing == .listening, !ear.talking || UIAccessibility.isVoiceOverRunning { Button("Cancel") { ear.cancel() }.padding(.trailing, 8) }
                    }
                    .frame(minHeight: 48)
                }
                if text.isEmpty && shot == nil {
                    // Strangers can't be sent pictures, or send them.
                    if to != .anyone && heard && ear.doing == .nothing { Attach { [was = to] s in if was == to { shot = s } } }
                    Mic(ear: ear, on: heard, talk: to == .anyone ? nil : { [was = to] s in if was == to { talk(s) } }) { [was = to] t in if was == to { text = t } }
                } else {
                    Button(action: send) { Group { if posting { ProgressView().tint(.onSky) } else { Image(systemName: "arrow.up").font(.subheadline.bold()) } }.frame(width: 32, height: 32).foregroundStyle(Color.onSky).background(Color.sky, in: .circle).frame(width: 44, height: 48).contentShape(.rect) }
                        .buttonStyle(.plain).accessibilityLabel("Send").disabled(!ready).opacity(ready ? 1 : 0.4)
                }
            }
            .padding(.leading, 18).padding(.trailing, 4)
            .background(Color.panel, in: .rect(cornerRadius: 24)).overlay { RoundedRectangle(cornerRadius: 24).stroke(to == .anyone && ear.doing == .nothing ? Color.amber : .edge).allowsHitTesting(false) }
            .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, typing ? 8 : 22)
        }
        .background(Color.ink)
        .onAppear { if let c = model.calling { model.calling = nil; if model.now.contacts.contains(where: { $0.code == c }) { go(.one(c)) } } }
        .onChange(of: model.nearby, initial: true) { _, on in if on, !model.highRisk, model.publicOn { to = .anyone } }
        .onChange(of: looking, initial: true) { _, l in if let l { Task { await model.read(l) } } }
        .onChange(of: typing) { _, on in model.typing = on }
        .onDisappear { model.typing = false; ear.cancel() }
        // Exactly, and as of now, by the time it's sent.
        .onChange(of: meeting) { _, on in position.guiding += on ? 1 : -1 }
        .confirmationDialog(to == .met ? "Send exactly where you are to everyone you've met here?" : "Send exactly where you are to \(person?.name ?? "")?", isPresented: $meeting, titleVisibility: .visible) {
            Button("Send it") { if let h = position.here { quickly(nil, at: Place(lat: h.latitude, lon: h.longitude)) } }
        }
        .fullScreenCover(isPresented: Binding { going != nil } set: { if !$0 { going = nil } }) { if let going { ToSpot(place: going, position: position) { self.going = nil } } }
        .onChange(of: phase) { _, p in if p == .background { ear.cancel(); Speaker.one.stop() } }
        .onChange(of: model.highRisk) { _, on in if on { drafts[.anyone] = nil; if to == .anyone { text = ""; go(.met) } } }
        .onChange(of: model.publicOn) { _, on in if !on { drafts[.anyone] = nil; if to == .anyone { text = ""; go(.met) } } }
        .onChange(of: model.now.locked) { _, on in if on { (drafts, shot, unsent) = ([:], nil, nil); ear.cancel(); Speaker.one.stop() } }
        .onChange(of: model.now.contacts) { _, all in
            drafts = drafts.filter { d in if case .one(let c) = d.key { all.contains { $0.code == c } } else { true } }
            // They're gone. What was meant for them alone must not go to everyone.
            if case .one = to, person == nil { text = ""; go(.met) }
        }
        #if DEBUG
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "public", model.publicOn, !model.highRisk { to = .anyone } }
        #endif
    }
    private var turnOn: some View {
        VStack(spacing: 14) {
            Text("Or chat in Public").font(.title3.bold())
            Text("Read and write with anyone around, strangers too. They see a made-up name, not yours.").foregroundStyle(Color.quiet).multilineTextAlignment(.center)
            Button("Turn on Public") { model.publicOn = true; go(.anyone) }.buttonStyle(Big(fill: .raised, text: .paper))
        }
        .padding(.top, 36).padding(.horizontal, 16)
    }
    /// The chat in front, if it has new messages: they're being read now.
    private var looking: String? {
        guard model.tab == .chat, phase == .active, tag == nil else { return nil }
        let from: String
        switch to { case .met: from = ""; case .one(let c): from = c; case .anyone: return nil }
        return model.now.unread.contains(from) || from.isEmpty && model.newPin ? from : nil
    }
    /// Under our last message that arrived, and any that haven't. Nobody can tell in public, where we're anonymous.
    private func news(_ l: Line) -> String? {
        guard l.mine, to != .anyone, (l.photo?.sending ?? 0) == 0, l.photo?.lost != true else { return nil }
        guard l.got > 0 else { return "Sent" }
        guard l.id == said.last(where: { $0.mine && $0.got > 0 })?.id else { return nil }
        return to == .met ? "Delivered to \(l.got)" : "Delivered"
    }
    /// The message being answered. Gone if it's erased meanwhile.
    private var answered: Line? { answering.flatMap { id in said.first { $0.id == id } } }
    private func go(_ next: To) {
        guard next != to else { tag = nil; return }
        (answering, shot, unsent) = (nil, nil, nil)
        ear.cancel()
        drafts[to] = text.isEmpty ? nil : text
        text = drafts[next] ?? ""
        (to, tag, most) = (next, nil, 60)
    }
    /// Is there anyone it could go to?
    private var heard: Bool { to == .anyone || !model.now.contacts.isEmpty }
    private var ready: Bool { (shot != nil || !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty) && heard }
    private var hint: String {
        switch to {
        case .anyone: "Message everyone nearby"
        case .one: "Message only \(person?.name ?? "")"
        case .met: "Message \(model.now.contacts.count) people you've met"
        }
    }
    private var empty: String {
        if tag != nil { return "Nothing with this hashtag any more." }
        if to == .anyone { return "No messages yet. They're erased after 3 hours." }
        if model.now.contacts.isEmpty { return "Meet someone first: tap +, then Meet someone." }
        return to == .met ? "Only people you've met can read this. Messages are erased after 3 hours." : "Only the two of you can read this. Messages are erased after 3 hours."
    }
    /// Someone to talk to, with the name under it.
    private func face(_ name: String, icon: String? = nil, who: Contact? = nil, on: Bool, new: Bool = false, spoken: String? = nil, tap: @escaping () -> Void) -> some View {
        Button(action: tap) {
            VStack(spacing: 5) {
                // A gap inside the ring, so it shows on every colour.
                Group {
                    if let who { Who(c: who, size: on ? 39 : 48) }
                    else if let icon { Image(systemName: icon).font(.system(size: icon == "globe" ? 22 : 17)).foregroundStyle(Color.paper).frame(width: on ? 39 : 48, height: on ? 39 : 48).background(Color.raised, in: .circle) }
                }
                    .frame(width: 48, height: 48)
                    .overlay { if on { Circle().strokeBorder(Color.sky, lineWidth: 2.5) } }
                    .overlay(alignment: .topTrailing) { if new { Dot(size: 14, fill: .sky) } }
                Text(name).font(.caption.weight(on ? .semibold : .regular)).foregroundStyle(on ? Color.paper : .quiet).lineLimit(1)
            }
            .padding(.top, 2).frame(width: 66).contentShape(.rect)
        }
        .buttonStyle(.plain).accessibilityLabel((spoken ?? name) + (new ? ", new messages" : "")).accessibilityAddTraits(on ? .isSelected : [])
    }
    private func label(_ t: String) -> some View {
        let on = tag == t
        return Button { tag = on ? nil : t } label: {
            HStack(spacing: 6) { Text("#" + t).lineLimit(1); if on { Image(systemName: "xmark").font(.caption.bold()) } }.font(.subheadline.weight(.semibold)).padding(.horizontal, 10).frame(minHeight: 36)
                .foregroundStyle(on ? Color.onSky : .sky).background(on ? Color.sky : .clear, in: .capsule).padding(.vertical, 4).contentShape(.rect)
        }
        .accessibilityLabel("Hashtag \(t)").accessibilityAddTraits(on ? .isSelected : [])
    }
    private func say(_ t: String, _ icon: String, tap: @escaping () -> Void) -> some View {
        Button(action: tap) { HStack(spacing: 5) { Image(systemName: icon).accessibilityHidden(true); Text(t) }.font(.subheadline.weight(.semibold)).padding(.horizontal, 11).frame(minHeight: 44).foregroundStyle(Color.paper).background(Color.raised, in: .capsule).contentShape(.capsule) }
            .buttonStyle(.plain)
    }
    private func meet() {
        if position.here != nil { meeting = true }
        else if position.refused { model.say("Location is off for Crowdhum. Turn it on in Settings.") }
        else if position.asked { model.say("Your phone doesn't know where you are yet. Try again in a moment.") }
        else { position.ask() }
    }
    /// Sent at once, whatever's being written stays. With a place: meet there.
    private func quickly(_ t: String?, at place: Place? = nil) {
        let (whom, code, re) = (to, person?.code, answered?.id)
        if case .one = whom, code == nil { return }
        guard whom != .anyone, !quick else { return }
        quick = true
        Task {
            let away = await model.act { p in if let place { try p.meetHere(place: place, to: code) } else { try p.chat(text: t ?? "", to: code, re: re) } }
            if let away {
                if place == nil, answering == re { answering = nil }
                tag = nil
                reached(away)
                try? await Task.sleep(for: .seconds(1))
            }
            quick = false
        }
    }
    private func reached(_ away: UInt32) {
        if away > 0 { model.say(away == 1 ? "One person is out of reach. They'll get it if they come near within the hour." : "\(away) people are out of reach. They'll get it if they come near within the hour.") }
    }
    /// A voice message goes as soon as the microphone is let go.
    private func talk(_ s: Said) {
        let (whom, code, re) = (to, person?.code, answered?.id)
        if case .one = whom, code == nil { return }
        guard whom != .anyone else { return }
        unsent = nil
        Task {
            // Kept if it couldn't go, e.g. as a photo is still on its way.
            guard let away = await model.act({ try $0.sendTalk(mp4: s.file, secs: UInt32(s.seconds), to: code, re: re) }) else { if to == whom { unsent = s }; return }
            if answering == re { answering = nil }
            tag = nil
            reached(away)
        }
    }
    private func send() {
        let (t, whom, code, re, pic) = (text, to, person?.code, answered?.id, shot)
        // Whoever it was for just left.
        if case .one = whom, code == nil { return }
        if posting { return }
        posting = whom == .anyone
        Task {
            defer { posting = false }
            var away: UInt32 = 0
            if let pic, whom != .anyone {
                // Taken away first, so a second tap can't send it twice.
                shot = nil
                guard let n = await model.act({ try pic.video ? $0.sendVideo(mp4: pic.file, to: code, re: re) : $0.sendPhoto(jpeg: pic.file, to: code, re: re) }) else { if to == whom { shot = pic }; return }
                away = n
            }
            let words = !t.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            if whom == .anyone { guard await model.act({ try $0.post(text: t, re: re) }) != nil else { return } }
            else if words { guard let n = await model.act({ try $0.chat(text: t, to: code, re: pic == nil ? re : nil) }) else { return }; away = n }
            if answering == re { answering = nil }
            // Unless they went on writing meanwhile.
            if to == whom { if text == t { text = "" } } else { drafts[whom] = nil }
            // Or it would look as if it wasn't sent.
            if let tag, !tags(in: t).contains(tag) { self.tag = nil }
            reached(away)
        }
    }
}
private func tags(in text: String) -> Set<String> { text.contains("#") ? Set(splitTags(text: text).compactMap(\.tag)) : [] }

private struct PlanLine: View {
    @Environment(Model.self) private var model
    let p: Plan
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "flag.fill").foregroundStyle(p.sure ? Color.amber : Color.quiet)
            VStack(alignment: .leading, spacing: 2) {
                Text(p.what).font(.headline)
                Text("\(p.area), \(clock(p.starts))").font(.subheadline).foregroundStyle(Color.quiet)
                if let s = p.spot { Text("Meet at \(s)").font(.subheadline.bold()).foregroundStyle(Color.amber) }
            }
            Spacer(minLength: 0)
            if !p.backed && p.trouble == nil { Button("Back it") { Task { await model.act { try $0.back(id: p.id) } } }.buttonStyle(Small()) }
        }
        .padding(14).background(Color.panel, in: .rect(cornerRadius: 14))
    }
}

/// What a message answers: who, and how it began.
private struct Quoted: View {
    let q: Quote, ink: Color, name: Color
    var body: some View {
        HStack(spacing: 8) {
            Capsule().fill(name).frame(width: 3)
            VStack(alignment: .leading, spacing: 1) {
                if let t = q.text {
                    Text(q.mine ? "You" : q.from).font(.footnote.weight(.semibold)).foregroundStyle(name)
                    Text(t).font(.subheadline).foregroundStyle(ink.opacity(0.8)).lineLimit(1)
                } else { Text("A message you can't see").font(.subheadline.italic()).foregroundStyle(ink.opacity(0.8)) }
            }
            Spacer(minLength: 0)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

private struct Bubble: View {
    let line: Line
    /// For messages from strangers.
    let hide: (() -> Void)?, answer: () -> Void
    /// Whether ours got there.
    let news: String?
    /// Show how to get to the place in it.
    let way: () -> Void
    let tag: (String) -> Void
    @Environment(Model.self) private var model
    /// Held down: reactions, and what else can be done with it.
    @State private var held = false
    @State private var report: Report?
    @State private var replacing = false
    var body: some View {
        VStack(alignment: line.mine ? .trailing : .leading, spacing: 3) {
            if !line.mine { Text(line.from).font(.footnote.weight(.semibold)).foregroundStyle(hide == nil ? Color.sky : .quiet).padding(.leading, 14) }
            VStack(alignment: .leading, spacing: 6) {
                if let q = line.re { Quoted(q: q, ink: line.mine ? .onSky : .paper, name: line.mine ? .onSky : hide == nil ? .sky : .quiet) }
                if let p = line.photo, p.talk > 0 { Spoken(line: line, photo: p) } else if let p = line.photo { Picture(line: line, photo: p) } else { Text(words) }
                if line.meet, !model.highRisk { Button("Show the way", action: way).buttonStyle(Small(fill: line.mine ? .onSky : .panel)) }
                else if line.place != nil, !line.mine, !model.highRisk {
                    Button("Save on my map") { if model.now.parked == nil { keep() } else { replacing = true } }.buttonStyle(Small(fill: .panel))
                        .confirmationDialog("Replace the parking spot you saved?", isPresented: $replacing, titleVisibility: .visible) { Button("Replace it", action: keep) }
                }
            }
                .padding(.horizontal, line.photo == nil ? 14 : 8).padding(.vertical, line.photo == nil ? 10 : 8).foregroundStyle(line.mine ? Color.onSky : Color.paper).tint(line.mine ? Color.onSky : .sky)
                .background(line.mine ? Color.sky : Color.raised, in: .rect(cornerRadius: 18))
                .contentShape(.rect(cornerRadius: 18))
                // First, so a photo isn't opened as well.
                .highPriorityGesture(LongPressGesture(minimumDuration: 0.35).onEnded { _ in held = true })
                // In high-risk mode a buzz should only ever mean danger.
                .sensoryFeedback(trigger: held) { _, on in on && !model.highRisk ? .impact : nil }
                .popover(isPresented: $held) { options.presentationCompactAdaptation(.popover) }
                .reporting($report)
            if !line.reacts.isEmpty {
                // On the corner of the message.
                Button { held = true } label: { Chips(reacts: line.reacts) }
                    .buttonStyle(.plain).padding(.horizontal, 10).padding(.top, -8)
                    .accessibilityLabel(reactions)
            }
            if let news { Text(news).font(.caption).foregroundStyle(Color.quiet).padding(.trailing, 6) }
        }
        .frame(maxWidth: .infinity, alignment: line.mine ? .trailing : .leading).padding(line.mine ? .leading : .trailing, 50)
        .accessibilityElement(children: line.photo == nil ? .combine : .contain)
        .accessibilityValue(line.photo == nil ? reactions : "")
        .accessibilityAction(named: "React or reply") { held = true }
        // The only links in here are the hashtags made below; nothing is ever opened.
        .environment(\.openURL, OpenURLAction { u in
            if let t = u.absoluteString.dropFirst(4).removingPercentEncoding { tag(t) }
            return .handled
        })
    }
    private func keep() { Task { if await model.act({ try $0.keepParked(id: line.id) }) != nil { model.say("Saved. It's on your map.") } } }
    /// For reading aloud.
    private var reactions: String { aloud(line.reacts) }
    private var options: some View {
        VStack(alignment: .leading, spacing: 0) {
            Faces(id: line.id, reacts: line.reacts) { held = false }
            Divider()
            option("Reply", "arrowshape.turn.up.left", .paper, answer)
            if let hide { Divider(); option("Hide \(line.from)", "eye.slash", .coral, hide) }
            if !line.mine, !model.highRisk {
                Divider()
                // Once this menu is gone, as the question can't come up over it.
                option("Report", "exclamationmark.bubble", .coral) { Task { try? await Task.sleep(for: .seconds(0.5)); report = Report(what: "message", from: line.from, text: line.text, at: line.at, hide: hide.map { h in { h() } }) } }
            }
        }
        .frame(width: 302).foregroundStyle(Color.paper).background(Color.raised)
    }
    private func option(_ text: String, _ icon: String, _ color: Color, _ tap: @escaping () -> Void) -> some View {
        Button { held = false; tap() } label: { Label(text, systemImage: icon).frame(maxWidth: .infinity, minHeight: 48, alignment: .leading).padding(.horizontal, 16).contentShape(.rect) }.buttonStyle(.plain).foregroundStyle(color)
    }
    private var words: AttributedString {
        guard line.text.contains("#") else { return AttributedString(line.text) }
        return splitTags(text: line.text).reduce(into: AttributedString()) { all, b in
            var s = AttributedString(b.text)
            if let t = b.tag?.addingPercentEncoding(withAllowedCharacters: .alphanumerics) {
                s.link = URL(string: "tag:" + t)
                s.font = .body.bold()
                if line.mine { s.underlineStyle = .single }
            }
            all += s
        }
    }
}

func aloud(_ r: [Reaction]) -> String { r.map { "\($0.face) \($0.count)" + ($0.mine ? ", yours too" : "") }.joined(separator: ", ") }
/// The reactions something has, on a message or a plan.
struct Chips: View {
    let reacts: [Reaction]
    var body: some View {
        HStack(spacing: 4) {
            ForEach(reacts, id: \.face) { r in
                HStack(spacing: 3) { Text(r.face); if r.count > 1 { Text("\(r.count)").font(.footnote.weight(.semibold)).monospacedDigit() } }
                    .font(.subheadline).foregroundStyle(Color.paper).padding(.horizontal, 8).frame(minHeight: 28).background(Color.panel, in: .capsule)
                    .overlay { Capsule().stroke(r.mine ? Color.sky : .ink, lineWidth: 2) }
            }
        }
    }
}
/// To pick one from, and who picked what.
struct Faces: View {
    @Environment(Model.self) private var model
    let id: String, reacts: [Reaction], done: () -> Void
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 2) {
                ForEach(faces(), id: \.self) { f in
                    let on = reacts.contains { $0.face == f && $0.mine }
                    Button { done(); Task { await model.act { try $0.react(id: id, face: on ? nil : f) } } } label: { Text(f).font(.system(size: 28)).frame(width: 46, height: 46).background(on ? Color.sky : .clear, in: .circle) }
                        .buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
                }
            }
            .padding(8)
            // In public there are no names to show.
            if reacts.contains(where: { !$0.who.isEmpty }) {
                VStack(alignment: .leading, spacing: 4) { ForEach(reacts, id: \.face) { r in Text("\(r.face)  \(((r.mine ? ["You"] : []) + r.who).joined(separator: ", "))").font(.subheadline) } }
                    .padding(.horizontal, 16).padding(.bottom, 12)
            }
        }
    }
}
