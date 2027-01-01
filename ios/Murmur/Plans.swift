import SwiftUI

struct Plans: View {
    @Environment(Model.self) private var model
    var body: some View {
        VStack(spacing: 0) {
            Header(title: "Plans")
            ScrollView {
                VStack(spacing: 14) {
                    if model.now.plans.isEmpty { Text((model.now.contacts.isEmpty ? "Meet someone first, then tap + to propose a plan. " : "Tap + to propose one. ") + "Everyone sees what and when. The exact place appears shortly before it starts.").foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading) }
                    ForEach(model.now.plans) { p in Card(p: p) }
                    // The same for every plan, so only once. At a party or a conference there's nothing to explain.
                    if model.highRisk && !model.now.plans.isEmpty {
                        Divider()
                        DisclosureGroup("How plans work") {
                            Text("Several people each hold a piece of the key. Their phones release the pieces when it's time. Arresting the organizer neither stops it nor reveals the place.")
                                .foregroundStyle(Color.quiet).fontWeight(.regular).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
                        }
                        .font(.subheadline.weight(.semibold))
                    }
                }
                .padding(16)
            }
        }
        .background(Color.ink)
    }

    private struct Card: View {
        @Environment(Model.self) private var model
        let p: Plan
        @State private var wiping = false
        @State private var picking = false
        var body: some View {
            VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .firstTextBaseline) {
                    Text(p.what).font(.title3.bold())
                    Spacer()
                    Text(p.sure ? "Confirmed" : "Unconfirmed").font(.footnote.weight(.semibold)).padding(.horizontal, 10).padding(.vertical, 4)
                        .foregroundStyle(p.sure ? Color.onAmber : Color.quiet).background(p.sure ? Color.amber : .raised, in: .capsule)
                }
                VStack(alignment: .leading, spacing: 8) {
                    fact("clock", sentence(clock(p.starts)))
                    fact("mappin.and.ellipse", sentence(p.area))
                    fact("person", "From \(sender(p.from))")
                }
                if let t = p.trouble { Label(t, systemImage: "exclamationmark.triangle.fill").bold().foregroundStyle(Color.coral) }
                place
                if !p.backed && p.trouble == nil {
                    Button { Task { await model.act { try $0.back(id: p.id) } } } label: { Text("Back this plan").frame(maxWidth: .infinity) }.buttonStyle(Small(fill: .paper, text: .ink))
                }
                if p.holding && !model.highRisk {
                    if p.spot == nil { Text("Your phone helps show the place when it's time, so keep Crowdhum open.").font(.subheadline).foregroundStyle(Color.quiet) }
                } else if p.holding {
                    HStack {
                        Text("Your phone holds a piece of the key.").foregroundStyle(Color.quiet)
                        Spacer(minLength: 8)
                        Button("Wipe my piece") { wiping = true }.bold().foregroundStyle(Color.coral).frame(minHeight: 44)
                    }
                    .font(.subheadline)
                    .confirmationDialog("Wipe your piece of the key? It can't be undone. If too few pieces are left, the place never appears.", isPresented: $wiping, titleVisibility: .visible) {
                        Button("Wipe my piece", role: .destructive) { Task { await model.act { try $0.refuse(id: p.id) } } }
                    }
                }
                // Just what people think of it. Only backing it counts.
                HStack(spacing: 8) {
                    Button { picking = true } label: { Image(systemName: "face.smiling").font(.title3).foregroundStyle(Color.quiet).frame(width: 44, height: 44).background(Color.raised, in: .circle) }
                        .buttonStyle(.plain).accessibilityLabel("React").accessibilityValue(aloud(p.reacts))
                        .popover(isPresented: $picking) { Faces(id: p.id, reacts: p.reacts) { picking = false }.frame(width: 302).foregroundStyle(Color.paper).background(Color.raised).presentationCompactAdaptation(.popover) }
                    if !p.reacts.isEmpty { Button { picking = true } label: { Chips(reacts: p.reacts).frame(minHeight: 44) }.buttonStyle(.plain).accessibilityHidden(true) }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading).padding(16).background(Color.panel, in: .rect(cornerRadius: 14))
        }
        /// The one thing everybody waits for, so it has a box of its own.
        private var place: some View {
            HStack(spacing: 12) {
                Image(systemName: p.spot == nil ? "lock.fill" : "flag.fill").foregroundStyle(p.spot == nil ? Color.quiet : .amber).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    if let spot = p.spot { Text("Meet here").font(.subheadline).foregroundStyle(Color.quiet); Text(spot).font(.title3.bold()).foregroundStyle(Color.amber) }
                    else if !p.sure { Text("The exact place stays hidden until enough people you've met back this.").font(.subheadline) }
                    else if time(p.opens) > .now { Text("Exact place").font(.subheadline).foregroundStyle(Color.quiet); Text("Appears \(clock(p.opens))").bold() }
                    else { Text("Waiting for more phones to unlock the exact place.").font(.subheadline) }
                }
                Spacer(minLength: 0)
            }
            .padding(12).background(Color.raised, in: .rect(cornerRadius: 10))
        }
        private func fact(_ icon: String, _ text: String) -> some View {
            HStack(alignment: .firstTextBaseline, spacing: 10) { Image(systemName: icon).foregroundStyle(Color.quiet).frame(width: 22).accessibilityHidden(true); Text(text) }
        }
        private func sentence(_ s: String) -> String { s.prefix(1).uppercased() + s.dropFirst() }
    }
}

struct NewPlanSheet: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var ear = Ear()
    /// What we made of it, so they can see what was misheard.
    @State private var heard = ""
    @State private var what = ""
    @State private var area = ""
    @State private var spot = ""
    @State private var starts = Date.now.addingTimeInterval(2 * 3600)
    @State private var before = 30
    /// Who helps, once someone picked them. Until then a few people in reach.
    @State private var chosen: Set<String>?
    @State private var me = true
    @State private var more = false

    private var holders: Set<String> {
        // Who holds a piece matters more in high-risk mode, so there they're always picked by hand.
        chosen ?? (model.highRisk ? [] : Set(model.now.contacts.filter(\.reachable).prefix(4).map(\.code)))
    }
    private var count: Int { holders.count + (me ? 1 : 0) }
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 4) {
                        TextField(model.highRisk ? "What, e.g. silent vigil" : "What, e.g. watch the fireworks", text: $what)
                        Mic(ear: ear, on: ear.doing != .writing, words: fill).accessibilityHint(model.tongue == .en ? "Say the whole plan: what, when and where" : "Say what it is")
                    }
                    .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 8))
                } footer: { Text(hint) }
                Section {
                    ScrollView(.horizontal) { HStack(spacing: 6) { ForEach(quick, id: \.0) { q in Button { starts = q.1 } label: { Text(q.0).font(.subheadline.weight(.semibold)).padding(.horizontal, 11).frame(minHeight: 44).background(Color.raised, in: .rect(cornerRadius: 12)) }.buttonStyle(.plain) } } }.scrollIndicators(.hidden)
                    DatePicker("Starts", selection: $starts, in: Date.now.addingTimeInterval(60)...Date.now.addingTimeInterval(14 * 86400))
                }
                Section { TextField(model.highRisk ? "Exact place, e.g. courtyard steps" : "Exact place, e.g. under the clock tower", text: $spot) } footer: { Text("Hidden until shortly before it starts. Nobody can see it early, not even you.") }
                Section { TextField(model.highRisk ? "Roughly where, if you like, e.g. old bazaar" : "Roughly where, if you like, e.g. by the river", text: $area) } footer: { Text("Everyone who gets the plan can read this right away.") }
                if model.highRisk { Section { reveal }; Section { who } header: { Text("Who holds a piece of the key?") } footer: { Text(enough) } }
                else {
                    Section { DisclosureGroup("More options", isExpanded: $more) { reveal; Text("Whose phones help show the place?").font(.subheadline).foregroundStyle(Color.quiet); who }.tint(Color.sky) } footer: {
                        if count < 2 { Text(more ? enough : "Nobody you've met is in reach right now. A plan needs at least one of them.").foregroundStyle(Color.coral) } else { Text("\(shows) \(enough)") }
                    }
                }
            }
            .autocorrectionDisabled().scrollDismissesKeyboard(.interactively).scrollContentBackground(.hidden).background(Color.ink)
            .safeAreaInset(edge: .top) { GoesTo().frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 20).background(Color.ink) }
            // The usual place for it is behind this sheet.
            .safeAreaInset(edge: .bottom) {
                if let note = model.note { Text(note).font(.subheadline).padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Color.raised, in: .rect(cornerRadius: 14)).padding(12).onTapGesture { model.note = nil } }
            }
            .navigationTitle("Propose a plan").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Send", action: send).disabled(what.isEmpty || spot.isEmpty || !(2...10).contains(count) || ear.doing != .nothing) }
            }
        }
        .onDisappear { ear.cancel() }
        #if DEBUG
        .onAppear { if let s = UserDefaults.standard.string(forKey: "said") { fill(s) } }
        #endif
    }
    private var hint: String {
        switch ear.doing {
        case .listening: "Listening. Tap again when you're done."
        case .writing: "Writing it down."
        case .nothing: !heard.isEmpty ? "Heard: \"\(heard)\" Check it below." : model.tongue != .en ? "Or tap the mic and say what it is in \(model.tongue.name). Fill in when and where below." : model.highRisk ? "Or tap the mic and say it all: \"Silent vigil tomorrow at 6, meet at the courtyard steps\"" : "Or tap the mic and say it all: \"Watch the fireworks by the river at 9, meet under the clock tower\""
        }
    }
    /// Only what was said. The rest stays as it was.
    private func fill(_ said: String) {
        // When and where are only picked out of English.
        guard model.tongue == .en else { heard = said; what = said; return }
        let cal = Calendar.current, now = Date.now, c = cal.dateComponents([.weekday, .hour, .minute], from: now)
        let p = hearPlan(said: said, weekday: UInt32(((c.weekday ?? 2) + 5) % 7), minute: UInt32((c.hour ?? 0) * 60 + (c.minute ?? 0)))
        heard = said
        if !p.what.isEmpty { what = p.what }
        if !p.area.isEmpty { area = p.area }
        if !p.spot.isEmpty { spot = p.spot }
        if let m = p.starts, let day = cal.date(byAdding: .day, value: Int(m.day), to: cal.startOfDay(for: now)), let t = cal.date(bySettingHour: Int(m.minute / 60), minute: Int(m.minute % 60), second: 0, of: day) {
            starts = min(max(t, now.addingTimeInterval(120)), now.addingTimeInterval(14 * 86400 - 60))
        }
    }
    private var quick: [(String, Date)] {
        let cal = Calendar.current, now = Date.now
        var q = [("In 30 min", now.addingTimeInterval(1800)), ("1 hour", now.addingTimeInterval(3600))]
        if let t = cal.date(bySettingHour: 20, minute: 0, second: 0, of: now), t.timeIntervalSince(now) > 3600 { q.append(("Tonight", t)) }
        if let d = cal.date(byAdding: .day, value: 1, to: now), let t = cal.date(bySettingHour: 12, minute: 0, second: 0, of: d) { q.append(("Tomorrow", t)) }
        return q
    }
    private func early(_ m: Int) -> String { m == 120 ? "2 hours before" : m == 60 ? "1 hour before" : "\(m) min before" }
    private var shows: String { starts.addingTimeInterval(Double(-before * 60)) <= .now ? "The exact place appears as soon as enough people back the plan." : "The exact place appears \(early(before))." }
    private var enough: String {
        count < 2 ? "Pick at least 2, you included." : count == 2 ? "Both phones are needed. If one is \(model.highRisk ? "arrested" : "off") or away, the place never appears. 3 or more is safer." : "Any \(count / 2 + 1) of \(count) phones are enough to show it."
    }
    private var reveal: some View { Picker("Show the exact place", selection: $before) { ForEach([1, 10, 20, 30, 60, 120], id: \.self) { Text(early($0)).tag($0) } } }
    @ViewBuilder private var who: some View {
        Toggle("Me", isOn: $me)
        ForEach(model.now.contacts) { c in
            Toggle(c.reachable ? c.name : "\(c.name) (\(c.elsewhere == nil ? "can't be reached now" : model.away(c)))", isOn: .init(get: { holders.contains(c.code) }, set: { chosen = $0 ? holders.union([c.code]) : holders.subtracting([c.code]) })).disabled(!c.reachable && !holders.contains(c.code))
        }
    }
    private func send() {
        let s = UInt64(starts.timeIntervalSince1970)
        let p = NewPlan(what: what, area: area, spot: spot, starts: s, opens: s - UInt64(before * 60), holders: Array(holders), meToo: me)
        Task { if await model.act({ try $0.plan(p: p) }) != nil { spot = ""; heard = ""; dismiss() } }
    }
}
