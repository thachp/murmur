import SwiftUI

struct Plans: View {
    @Environment(Model.self) private var model
    @State private var making = false
    var body: some View {
        VStack(spacing: 0) {
            Header(title: "Plans", under: model.now.plans.isEmpty ? "None right now" : "\(model.now.plans.count) live")
            ScrollView {
                VStack(spacing: 14) {
                    if model.now.plans.isEmpty { Text("A plan's exact meeting place stays hidden until shortly before it starts.").foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(30) }
                    ForEach(model.now.plans) { Card(p: $0) }
                }
                .padding(16)
            }
            if model.now.contacts.isEmpty { Text("Meet someone first. A plan needs people.").font(.footnote).foregroundStyle(Color.quiet).padding(.bottom, 8) }
            Button("Propose a plan") { making = true }.buttonStyle(Big()).disabled(model.now.contacts.isEmpty).padding(.horizontal, 16).padding(.bottom, 10)
        }
        .background(Color.ink)
        #if DEBUG
        .onAppear { if UserDefaults.standard.string(forKey: "demo") == "newplan" { making = true } }
        #endif
        .sheet(isPresented: $making) { NewPlanSheet() }
    }

    private struct Card: View {
        @Environment(Model.self) private var model
        let p: Plan
        var body: some View {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .firstTextBaseline) {
                    Text(p.what).font(.title3.bold())
                    Spacer()
                    Text(p.sure ? "Confirmed" : "Unconfirmed").font(.footnote.weight(.semibold)).padding(.horizontal, 10).padding(.vertical, 4)
                        .foregroundStyle(p.sure ? Color.onAmber : Color.quiet).background(p.sure ? Color.amber : .raised, in: .capsule)
                }
                Text("\(p.area), \(clock(p.starts)). From \(p.from.isEmpty ? "you" : p.from)").foregroundStyle(Color.quiet)
                VStack(alignment: .leading, spacing: 4) {
                    if let spot = p.spot { Text("Meet here").font(.subheadline).foregroundStyle(Color.quiet); Text(spot).font(.title3.bold()).foregroundStyle(Color.amber) }
                    else if !p.sure { Text("The meeting place won't appear unless enough people you've met back this plan.") }
                    else if time(p.opens) > .now { Text("The meeting place appears here").font(.subheadline).foregroundStyle(Color.quiet); Text(clock(p.opens)).font(.title3.bold()) }
                    else { Text("Waiting for the meeting place. It needs a few more people's pieces.") }
                }
                .padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Color.ink, in: .rect(cornerRadius: 12))
                if !p.backed { Button("Back this plan") { Task { await model.act { try $0.back(id: p.id) } } }.buttonStyle(Small(fill: .paper, text: .ink)) }
                DisclosureGroup("How this works") {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("The place is locked with a key split between several people. When it's time, their phones send out the pieces by themselves, and any phone with enough pieces can show the place. Arresting the organizer doesn't stop it or reveal it.")
                        if p.holding {
                            Text("Your phone holds a piece.").bold()
                            Button("Wipe my piece") { Task { await model.act { try $0.refuse(id: p.id) } } }.buttonStyle(Small(fill: .raised, text: .coral))
                        }
                    }
                    .font(.subheadline).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
                }
                .font(.subheadline.weight(.semibold))
            }
            .padding(16).background(Color.panel, in: .rect(cornerRadius: 16))
        }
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
                Section { TextField("What, like: silent vigil", text: $what); TextField("Roughly where, like: old bazaar", text: $area) } footer: { Text("Everyone who gets the plan can read this, so keep the place vague.") }
                Section {
                    DatePicker("Starts", selection: $starts, in: Date.now.addingTimeInterval(120)...Date.now.addingTimeInterval(14 * 86400))
                    Picker("Show the exact place", selection: $before) { ForEach([1, 10, 20, 30, 60, 120], id: \.self) { Text($0 == 120 ? "2 hours before" : $0 == 60 ? "1 hour before" : "\($0) min before").tag($0) } }
                }
                Section { TextField("Exact place, like: courtyard steps", text: $spot) } footer: { Text("Locked as soon as you send it. Nobody can see it early, not even you.") }
                Section {
                    Toggle("Me", isOn: $me)
                    ForEach(model.now.contacts) { c in
                        Toggle(c.reachable ? c.name : "\(c.name) (can't be reached now)", isOn: .init(get: { holders.contains(c.code) }, set: { if $0 { holders.insert(c.code) } else { holders.remove(c.code) } })).disabled(!c.reachable)
                    }
                } header: { Text("Who holds a piece of the key?") } footer: {
                    Text(count < 2 ? "Pick at least 2, you included." : count == 2 ? "Both are needed. If one is arrested or away, the place never appears. 3 or more is safer." : "Any \(count / 2 + 1) of these \(count) are enough to show the place.")
                }
            }
            .autocorrectionDisabled().scrollContentBackground(.hidden).background(Color.ink)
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
