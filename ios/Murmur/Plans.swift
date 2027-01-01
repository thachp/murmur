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
    @State private var what = ""
    @State private var area = ""
    @State private var spot = ""
    @State private var starts = Date.now.addingTimeInterval(2 * 3600)
    @State private var before = 30
    @State private var holders: Set<String> = []
    @State private var me = true

    private var count: Int { holders.count + (me ? 1 : 0) }
    var body: some View {
        NavigationStack {
            Form {
                Section { TextField(model.highRisk ? "What, e.g. silent vigil" : "What, e.g. watch the fireworks", text: $what); TextField(model.highRisk ? "Roughly where, e.g. old bazaar" : "Roughly where, e.g. by the river", text: $area) } footer: { Text("Everyone who gets the plan can read this, so keep the place vague.") }
                Section {
                    DatePicker("Starts", selection: $starts, in: Date.now.addingTimeInterval(120)...Date.now.addingTimeInterval(14 * 86400))
                    Picker("Show the exact place", selection: $before) { ForEach([1, 10, 20, 30, 60, 120], id: \.self) { Text($0 == 120 ? "2 hours before" : $0 == 60 ? "1 hour before" : "\($0) min before").tag($0) } }
                }
                Section { TextField(model.highRisk ? "Exact place, e.g. courtyard steps" : "Exact place, e.g. under the clock tower", text: $spot) } footer: { Text("Locked as soon as you send it. Nobody can see it early, not even you.") }
                Section {
                    Toggle("Me", isOn: $me)
                    ForEach(model.now.contacts) { c in
                        Toggle(c.reachable ? c.name : "\(c.name) (\(c.elsewhere == nil ? "can't be reached now" : model.away(c)))", isOn: .init(get: { holders.contains(c.code) }, set: { if $0 { holders.insert(c.code) } else { holders.remove(c.code) } })).disabled(!c.reachable)
                    }
                } header: { Text(model.highRisk ? "Who holds a piece of the key?" : "Whose phones help show the place?") } footer: {
                    Text(count < 2 ? "Pick at least 2, you included." : count == 2 ? "Both are needed. If one is \(model.highRisk ? "arrested" : "off") or away, the place never appears. 3 or more is safer." : "Any \(count / 2 + 1) of these \(count) are enough to show the place.")
                }
            }
            .autocorrectionDisabled().scrollContentBackground(.hidden).background(Color.ink)
            .safeAreaInset(edge: .top) { GoesTo().frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 20).background(Color.ink) }
            .navigationTitle("Propose a plan").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Send", action: send).disabled(what.isEmpty || area.isEmpty || spot.isEmpty || !(2...10).contains(count)) }
            }
        }
    }
    private func send() {
        let s = UInt64(starts.timeIntervalSince1970)
        let p = NewPlan(what: what, area: area, spot: spot, starts: s, opens: s - UInt64(before * 60), holders: Array(holders), meToo: me)
        Task { if await model.act({ try $0.plan(p: p) }) != nil { spot = ""; dismiss() } }
    }
}
