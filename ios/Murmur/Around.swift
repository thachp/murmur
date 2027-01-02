import CoreLocation
import SwiftUI
import UniformTypeIdentifiers

/// Where this phone is. Worked out by the phone itself. Only sent to someone you let find you, by `Tabs`.
@MainActor @Observable
final class Position: NSObject, CLLocationManagerDelegate {
    var here: CLLocationCoordinate2D?
    /// By how many meters that may be wrong.
    var off = 0.0
    /// Which way the phone points: 0 is north, 90 east. Only known while `guiding`.
    var heading: Double?
    /// How many screens need to know exactly, or let someone else know.
    var guiding = 0 { didSet { if (guiding > 0) != (oldValue > 0) { settle() } } }
    var refused = false
    var asked = false
    @ObservationIgnored private let gps = CLLocationManager()
    override init() {
        super.init()
        #if DEBUG
        if UserDefaults.standard.string(forKey: "demo") != nil { here = UserDefaults.standard.string(forKey: "demo")!.hasPrefix("store") ? .init(latitude: 47.6212, longitude: -122.3510) : .init(latitude: 35.6892, longitude: 51.389); heading = 20; asked = true; return }
        #endif
        gps.delegate = self
        gps.headingFilter = 3
        settle()
    }
    private func settle() {
        #if DEBUG
        if UserDefaults.standard.string(forKey: "demo") != nil { return }
        #endif
        // Costs more battery, so only while someone is walking toward something.
        gps.desiredAccuracy = guiding > 0 ? kCLLocationAccuracyBest : kCLLocationAccuracyNearestTenMeters
        gps.distanceFilter = guiding > 0 ? 3 : 20
        if guiding > 0 { gps.startUpdatingHeading() } else { gps.stopUpdatingHeading(); heading = nil }
    }
    func ask() { asked = true; gps.requestWhenInUseAuthorization() }
    nonisolated func locationManagerDidChangeAuthorization(_ m: CLLocationManager) {
        let s = m.authorizationStatus
        Task { @MainActor in
            refused = s == .denied || s == .restricted
            if s == .authorizedWhenInUse || s == .authorizedAlways { asked = true; gps.startUpdatingLocation() }
        }
    }
    nonisolated func locationManager(_ m: CLLocationManager, didUpdateLocations all: [CLLocation]) {
        guard let l = all.last else { return }
        let c = l.coordinate, o = l.horizontalAccuracy
        Task { @MainActor in (here, off) = (c, max(0, o)) }
    }
    nonisolated func locationManager(_ m: CLLocationManager, didUpdateHeading h: CLHeading) {
        let d: Double? = h.headingAccuracy < 0 ? nil : h.trueHeading >= 0 ? h.trueHeading : h.magneticHeading
        Task { @MainActor in if guiding > 0 { heading = d } }
    }
    nonisolated func locationManager(_ m: CLLocationManager, didFailWithError error: Error) {}
    func away(_ s: Square) -> Away? { here.flatMap { murmur_away(s, $0) } }
}
private func murmur_away(_ s: Square, _ c: CLLocationCoordinate2D) -> Away? { away(square: s, lat: c.latitude, lon: c.longitude) }

struct Spot: Hashable, Identifiable {
    var east = 0, north = 0
    var id: Self { self }
    /// The same place, seen from the square we've since walked to. Both are numbered from the equator and Greenwich.
    func from(_ now: Spot, was: Spot) -> Spot { Spot(east: east - now.east + was.east, north: north - now.north + was.north) }
}
extension Position {
    var cell: Spot? { here.map { Spot(east: Int(($0.longitude * 1000).rounded(.down)), north: Int(($0.latitude * 1000).rounded(.down))) } }
}

struct Around: View {
    @Environment(Model.self) private var model
    let position: Position
    @Binding var warning: Spot?
    let streets: Streets
    @State private var center = 0
    @State private var opening = false
    @State private var listing = false
    /// The square that was tapped.
    @State private var chosen: Spot?
    /// The square that was held, when there's more than one thing to do there.
    @State private var held: Spot?
    @State private var sharing = UserDefaults.standard.string(forKey: "demo") == "sharepin" ? Spot(east: 2, north: 3) : nil
    /// Whether all pins show.
    @State private var pinned = UserDefaults.standard.string(forKey: "pinned") != nil
    /// Whether all warnings show, rather than one.
    @State private var spread = UserDefaults.standard.string(forKey: "spread") != nil

    var body: some View {
        Group {
            if let here = position.here, let on = streets.here(here) { whole(here, on.area, nearEdge: on.nearEdge) } else { plain }
        }
        .background(Color.ink)
        .confirmationDialog("What's there?", isPresented: .init { held != nil } set: { if !$0 { held = nil } }, titleVisibility: .visible, presenting: held) { s in
            Button("Send a warning") { warning = s }
            Button("Share something nice") { sharing = s }
        }
        .fullScreenCover(item: $sharing) { Share(spot: $0, position: position) }
        // A new warning never waits behind pins.
        .onChange(of: model.now.alerts.count) { was, now in if now > was { pinned = false; if let c = chosen, pins[c] != nil { chosen = nil } } }
        .fileImporter(isPresented: $opening, allowedContentTypes: [.data]) { if case .success(let f) = $0 { streets.open(f, model) } }
        .sheet(isPresented: $listing) { YourMaps(streets: streets, here: position.here) }
        .onChange(of: position.cell) { was, now in if let was, let now { chosen = chosen?.from(now, was: was) } }
        #if DEBUG
        .onAppear {
            if UserDefaults.standard.string(forKey: "demo").map({ $0.hasPrefix("streets") || $0 == "storemap" }) == true, let here = position.here { streets.save(around: here, model) }
        }
        #endif
    }
    private var under: String { model.now.near == 0 ? "Nobody connected yet" : "\(model.now.near) connected nearby" }
    private var told: String? { chosen.map { ($0 == Spot() ? "Where you are" : words($0) + " of you") + (model.heldMap ? "" : social ? ". Hold it to warn or share" : ". Hold it to warn") } }
    /// Sharing shows where you were, so not in high-risk mode.
    private var social: Bool { !model.highRisk }
    /// The streets all over the screen, with everything else on top.
    private func whole(_ here: CLLocationCoordinate2D, _ area: Area, nearEdge: Bool) -> some View {
        GeometryReader { room in
            StreetMap(area: area, here: here, marks: marks, picked: chosen, car: car, pins: pins, shots: model.pinShots, center: center, showing: model.tab == .around, fresh: model.unseen, hold: warn) { chosen = $0 }
                .id(area.id).ignoresSafeArea(edges: .top)
            VStack(alignment: .trailing, spacing: 8) {
                // Dark behind it, so it reads on any street.
                Header(title: "Map", under: under).padding(.bottom, 20)
                    .background { LinearGradient(colors: [.ink, .ink.opacity(0.92), .ink.opacity(0.8), .clear], startPoint: .top, endPoint: .bottom).ignoresSafeArea(edges: .top).allowsHitTesting(false) }
                Group {
                    Button { center += 1 } label: { round("location.fill") }.accessibilityLabel("Back to where you are")
                    options(area) { round("ellipsis") }.accessibilityLabel("Map options")
                }
                .padding(.trailing, 12)
                Spacer(minLength: 0)
            }
            below(here, area, nearEdge: nearEdge, most: room.size.height * 0.5).frame(maxHeight: .infinity, alignment: .bottom)
        }
    }
    private func round(_ icon: String) -> some View { Image(systemName: icon).foregroundStyle(Color.sky).frame(width: 44, height: 44).background(Color.ink.opacity(0.85), in: .circle) }
    private func pill(_ t: String) -> some View { Text(t).font(.footnote.weight(.semibold)).padding(.horizontal, 12).padding(.vertical, 8).background(Color.ink.opacity(0.85), in: .capsule) }
    /// The warning on the square that was tapped, or else the first one. The others are a tap away.
    private func below(_ here: CLLocationCoordinate2D, _ area: Area, nearEdge: Bool, most: CGFloat) -> some View {
        let all = model.now.alerts, parked = !model.highRisk && model.now.parked != nil
        // A tap on a pin shows what's there, and nothing else.
        let there = chosen.flatMap { pins[$0] } ?? [], nice = pinned ? model.pins : there
        let first = chosen.flatMap { marks[$0] } ?? (nice.isEmpty ? all.first : nil)
        let more = all.count > 1 || !all.isEmpty && parked
        return VStack(alignment: .leading, spacing: 8) {
            if !all.isEmpty, let told { pill(told) }
            HStack(alignment: .bottom) {
                if !model.pins.isEmpty { Button { pinned.toggle(); spread = false } label: { pill(pinned ? "Hide pins" : model.pins.count == 1 ? "1 pin" : "\(model.pins.count) pins") }.buttonStyle(.plain) }
                if pinned {} else if all.isEmpty, let told { pill(told) }
                else if more { Button { spread.toggle() } label: { pill(spread ? "Show less" : all.count > 1 ? "All \(all.count) warnings" : "Your car") }.buttonStyle(.plain) }
                else if told == nil, !model.heldMap { pill("Hold the map to warn" + (social ? " or share" : "")) }
                Spacer(minLength: 8)
                Text("\u{a9} OpenStreetMap").font(.caption2).foregroundStyle(Color.quiet).lineLimit(1).fixedSize().padding(.horizontal, 6).padding(.vertical, 2).background(Color.ink.opacity(0.7), in: .rect(cornerRadius: 4))
            }
            let cards = VStack(spacing: 10) {
                if streets.progress != nil { SaveStreets(streets: streets, here: here).modifier(Card()) }
                else if nearEdge && streets.notNow != area.id { SaveStreets(streets: streets, here: here, edge: area).modifier(Card()) }
                ForEach(nice, id: \.id) { p in PinCard(p: p, away: position.away(p.square)).transition(.move(edge: .bottom).combined(with: .opacity)) }
                ForEach(pinned ? [] : spread && more ? all : first.map { [$0] } ?? []) { a in AlertRow(a: a, away: a.square.flatMap(position.away)).transition(.move(edge: .bottom).combined(with: .opacity)) }
                // A place only you need, and it says a lot about you.
                if parked, !pinned, spread || all.isEmpty && nice.isEmpty { ParkedCard(position: position) }
            }
            AtMost(height: most) { ViewThatFits(in: .vertical) { cards; ScrollView { cards }.scrollIndicators(.hidden) } }
        }
        // Clear of the + button.
        .padding(.horizontal, 12).padding(.bottom, 26)
        .animation(.snappy, value: spread).animation(.snappy, value: all.map(\.id)).animation(.snappy, value: first?.id).animation(.snappy, value: nice.map(\.id))
    }
    /// Without streets, or without knowing where we are.
    private var plain: some View {
        VStack(spacing: 0) {
            Header(title: "Map", under: under)
            ScrollView {
                VStack(spacing: 10) {
                    if let here = position.here {
                        Grid7(marks: marks, picked: chosen, car: car.flatMap { p in position.cell.map { Spot(east: Int((p.lon * 1000).rounded(.down)) - $0.east, north: Int((p.lat * 1000).rounded(.down)) - $0.north) } }, hold: warn) { chosen = $0 }
                        HStack(alignment: .top) {
                            Text(told ?? (social ? "Hold a square to warn or share" : "Hold a square to warn about it")).font(.footnote).foregroundStyle(Color.quiet)
                            Spacer()
                            if !streets.areas.isEmpty { options(nil) { Text("Map options").font(.footnote.weight(.semibold)).frame(minHeight: 32) } }
                        }
                        SaveStreets(streets: streets, here: here)
                    } else { place }
                    if model.now.alerts.isEmpty { Text("No warnings").foregroundStyle(Color.quiet).frame(maxWidth: .infinity, alignment: .leading) }
                    ForEach(model.now.alerts) { a in AlertRow(a: a, away: a.square.flatMap(position.away)) }
                    ForEach(model.pins, id: \.id) { p in PinCard(p: p, away: position.away(p.square)) }
                    if !model.highRisk { ParkedCard(position: position) }
                }
                .padding(16)
            }
        }
    }
    private var car: Place? { model.highRisk ? nil : model.now.parked?.place }
    private func warn(_ s: Spot) {
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        chosen = s
        model.heldMap = true
        if social { held = s } else { warning = s }
    }
    private func options(_ on: Area?, label: () -> some View) -> some View {
        Menu {
            if let on { ShareLink(item: on.file) { Label("Give this map to someone", systemImage: "square.and.arrow.up") } }
            Button("Open a map file", systemImage: "folder") { opening = true }
            if let on { Button("Update this map", systemImage: "arrow.clockwise") { streets.update(on, model) } }
            Button("Your maps", systemImage: "map") { listing = true }
        } label: { label() }
    }
    private var place: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(position.refused ? "Location is off for Crowdhum" : position.asked ? "Finding where you are..." : "Where are you?").font(.headline)
            Text(position.refused ? "Turn it on in Settings to see and send warnings." : "Shows how far away a danger is. Other people only get your place with a warning, as a 100 meter square." + (model.savesMaps ? " The street map saves itself, so the map server sees your internet address and which 20 km area you're in." : "")).foregroundStyle(Color.quiet)
            if position.refused { Button("Open Settings") { if let u = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(u) } }.buttonStyle(Small()) }
            else if !position.asked { Button("Use my location") { position.ask() }.buttonStyle(Small()) }
        }
        .padding(.vertical, 8).frame(maxWidth: .infinity, alignment: .leading)
    }
    private var pins: [Spot: [Pin]] {
        Dictionary(grouping: model.pins.compactMap { p in position.away(p.square).map { (Spot(east: Int($0.east), north: Int($0.north)), p) } }) { $0.0 }.mapValues { $0.map(\.1) }
    }
    private var marks: [Spot: Alert] {
        var m: [Spot: Alert] = [:]
        for a in model.now.alerts { if let s = a.square, let w = position.away(s) { let k = Spot(east: Int(w.east), north: Int(w.north)); if m[k] == nil { m[k] = a } } }
        return m
    }
}

private struct Card: ViewModifier { func body(content: Content) -> some View { content.padding(.horizontal, 14).background(Color.panel, in: .rect(cornerRadius: 16)).overlay { RoundedRectangle(cornerRadius: 16).stroke(Color.edge) } } }
/// As high as what's in it, up to a point.
private struct AtMost: Layout {
    let height: CGFloat
    func sizeThatFits(proposal p: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { subviews.first?.sizeThatFits(.init(width: p.width, height: min(p.height ?? height, height))) ?? .zero }
    func placeSubviews(in b: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) { subviews.first?.place(at: b.origin, proposal: .init(b.size)) }
}

/// A warning, on the map screen and in the chat.
struct AlertRow: View {
    @Environment(Model.self) private var model
    let a: Alert, away: Away?
    @State private var report: Report?
    var body: some View {
        // Swiped left, there's a button to take it off this phone.
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                row.containerRelativeFrame(.horizontal)
                Button { Task { await model.clear(a) } } label: { Text("Clear").font(.headline).padding(.horizontal, 22).frame(maxHeight: .infinity).foregroundStyle(Color.onCoral).background(Color.coral, in: .rect(cornerRadius: 14)) }.buttonStyle(.plain)
            }
            .fixedSize(horizontal: false, vertical: true).scrollTargetLayout()
        }
        .scrollIndicators(.hidden).scrollTargetBehavior(.viewAligned)
        .accessibilityAction(named: "Clear") { Task { await model.clear(a) } }
        // Here rather than as a menu, or the whole warning would be read out as one.
        .accessibilityActions { if !a.from.isEmpty { more } }
        .reporting($report)
    }
    /// What else can be done with someone else's.
    @ViewBuilder private var more: some View {
        Button("Hide this warning", systemImage: "eye.slash") { Task { await model.hide(a) } }
        if !model.highRisk { Button("Report", systemImage: "exclamationmark.bubble", role: .destructive) { report = Report(what: "warning", from: a.from, text: "\(title), \(a.sure ? "confirmed" : "unconfirmed")\(a.text.isEmpty || a.danger == nil ? "" : ": " + a.text)", at: a.at, hide: isStranger(a.from) ? { await model.hide(a) } : nil) } }
    }
    private var ink: Color { a.sure ? .onAmber : .paper }
    private var fill: Color { a.danger?.fill ?? .amber }
    private var row: some View {
        HStack(alignment: .top, spacing: 12) {
            // Dark on a confirmed one, which is bright all over.
            Image(systemName: a.danger?.icon ?? "figure.walk").font(.system(size: 20, weight: .semibold)).foregroundStyle(fill)
                .frame(width: 46, height: 46).background(a.sure ? Color.onAmber : fill.opacity(0.16), in: .circle).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline) { Text(title).font(.headline); Spacer(minLength: 8); Text(ago(a.at)).font(.footnote.weight(.semibold)).foregroundStyle(a.sure ? Color.onAmber : .quiet)
                    // Larger to the touch than it looks.
                    if !a.from.isEmpty { Menu { more } label: { Image(systemName: "ellipsis").foregroundStyle(a.sure ? Color.onAmber : .quiet).frame(width: 44, height: 44).contentShape(.rect) }.padding(.vertical, -14).padding(.trailing, -12).padding(.leading, -8).accessibilityHidden(true) }
                }
                if let p = place { Label(p, systemImage: "location.fill").labelStyle(Tight()).font(.subheadline.weight(.semibold)) }
                if !own { Label(a.sure ? "Confirmed" : a.danger == .help ? "Unconfirmed, so be careful" : "Unconfirmed, may be false", systemImage: a.sure ? "checkmark.seal.fill" : "questionmark.circle").labelStyle(Tight()).font(.subheadline.weight(.semibold)).foregroundStyle(a.sure ? Color.onAmber : fill) }
                if let u = under { Text(u).font(.subheadline).foregroundStyle(a.sure ? Color.onAmber : .quiet) }
                // Under the text, so that gets the full width. Always in sight, as it's what confirms a warning.
                if !a.sure && !a.backed { Button("I see it") { Task { await model.act { try $0.back(id: a.id) } } }.buttonStyle(Small()).padding(.top, 6) }
            }
        }
        .padding(14).foregroundStyle(ink)
        .background(a.sure ? fill : .panel, in: .rect(cornerRadius: 16))
        .overlay { if !a.sure && a.danger == .help { RoundedRectangle(cornerRadius: 16).stroke(Color.amber, lineWidth: 2) } else if !a.sure { RoundedRectangle(cornerRadius: 16).stroke(Color.edge, style: .init(lineWidth: 1.5, dash: [6, 5])) } }
        .accessibilityElement(children: .combine)
    }
    /// Our own call for help: nobody has to tell us whether it's true.
    private var own: Bool { a.danger == .help && a.from.isEmpty && !a.sure }
    private var title: String {
        guard let d = a.danger else { return "Go: \(a.text)" }
        return d == .help ? (a.from.isEmpty ? "You asked for help" : "Someone needs help") : d.name
    }
    private var place: String? { a.danger == nil || own ? nil : away.map { $0.words == "here" ? "Right here" : $0.words } ?? "Place unknown" }
    private var under: String? {
        if own { return "This doesn't call emergency services." }
        if a.sure { return a.text.isEmpty || a.danger == nil ? nil : a.text }
        return "From \(sender(a.from))"
    }
}
private struct Tight: LabelStyle { func makeBody(configuration: Configuration) -> some View { HStack(alignment: .firstTextBaseline, spacing: 5) { configuration.icon.font(.footnote); configuration.title } } }

/// Offers to save the map of this area, and shows how far along it is.
struct SaveStreets: View {
    @Environment(Model.self) private var model
    let streets: Streets, here: CLLocationCoordinate2D
    /// The map whose edge is near, if that's why this shows.
    var edge: Area?
    @State private var opening = false
    @State private var listing = false
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let p = streets.progress {
                Text(streets.megabytes == 0 ? "Finding your streets..." : "Saving the map, \(streets.megabytes) MB").font(.headline)
                ProgressView(value: p).tint(.sky)
                Button("Stop") { streets.stop() }.buttonStyle(Small())
            } else if streets.full {
                Text(edge == nil ? "No streets saved here" : "Your map ends near here").font(.headline)
                Text("You have \(Streets.most) maps, the most Crowdhum keeps. Delete one to save this area.").font(.subheadline).foregroundStyle(Color.quiet)
                HStack {
                    Button("Your maps") { listing = true }.buttonStyle(Small(fill: .paper, text: .ink))
                    if let edge { Button("Not now") { streets.notNow = edge.id }.buttonStyle(Small()) }
                }
            } else {
                Text(edge == nil ? "Save the streets here" : "Your map ends near here. Save the next area?").font(.headline)
                Text((model.savesMaps && streets.trying ? "Saves by itself when there's internet, or tap Save. " : "Needs internet once. ") + "The map server sees your internet address and which 20 km area you're in. Your network can tell it's a map for Crowdhum.").font(.subheadline).foregroundStyle(Color.quiet)
                HStack {
                    Button("Save") { streets.save(around: here, model) }.buttonStyle(Small(fill: .paper, text: .ink))
                    if let edge { Button("Not now") { streets.notNow = edge.id }.buttonStyle(Small()) }
                    else { Button("I have the file") { opening = true }.buttonStyle(Small()) }
                }
            }
        }
        .padding(.vertical, 8).frame(maxWidth: .infinity, alignment: .leading)
        .fileImporter(isPresented: $opening, allowedContentTypes: [.data]) { if case .success(let f) = $0 { streets.open(f, model) } }
        .sheet(isPresented: $listing) { YourMaps(streets: streets, here: here) }
    }
}

/// The saved maps, and where each one is.
struct YourMaps: View {
    @Environment(\.dismiss) private var dismiss
    let streets: Streets, here: CLLocationCoordinate2D?
    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(streets.areas) { a in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(title(a)).font(.headline)
                                Text("Saved \(a.saved.formatted(date: .abbreviated, time: .omitted)), \(max(1, a.bytes / 1_000_000)) MB").font(.subheadline).foregroundStyle(Color.quiet)
                            }
                            Spacer()
                            Button { streets.delete(a) } label: { Image(systemName: "trash").foregroundStyle(Color.coral).frame(width: 44, height: 44) }
                                .buttonStyle(.plain).accessibilityLabel("Delete the map: \(title(a))")
                        }
                    }
                } footer: { Text(streets.areas.isEmpty ? "No maps saved." : "Up to \(Streets.most) maps. They work without internet.") }
                .listRowBackground(Color.panel)
            }
            .scrollContentBackground(.hidden).background(Color.ink)
            .navigationTitle("Your maps").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
        }
    }
    private func title(_ a: Area) -> String { here.map { mapPlace(map: a.bounds, lat: $0.latitude, lon: $0.longitude) } ?? "Street map" }
}

/// You in the middle, three squares each way.
struct Grid7: View {
    let marks: [Spot: Alert], picked: Spot?
    /// Where we parked.
    var car: Spot?
    var hold: ((Spot) -> Void)?
    let tap: (Spot) -> Void
    var body: some View {
        Grid(horizontalSpacing: 3, verticalSpacing: 3) {
            ForEach(0..<7, id: \.self) { row in
                GridRow { ForEach(0..<7, id: \.self) { col in cell(Spot(east: col - 3, north: 3 - row)) } }
            }
        }
    }
    private func cell(_ s: Spot) -> some View {
        let a = marks[s], me = s == Spot()
        return Button { tap(s) } label: {
            ZStack {
                RoundedRectangle(cornerRadius: 6).fill(a?.sure == true ? (a?.danger?.fill ?? .amber) : Color.raised)
                if let a, !a.sure { RoundedRectangle(cornerRadius: 6).stroke(Color.quiet, style: .init(lineWidth: 1.5, dash: [4, 3])) }
                if picked == s { RoundedRectangle(cornerRadius: 6).stroke(Color.sky, lineWidth: 3) }
                if let d = a?.danger { Image(systemName: d.icon).foregroundStyle(a?.sure == true ? Color.onAmber : Color.quiet) }
                else if car == s { Image(systemName: "car.fill").foregroundStyle(me ? Color.sky : .paper) }
                else if me { VStack(spacing: 2) { Circle().fill(Color.sky).frame(width: 12, height: 12); Text("You").font(.caption2.bold()).foregroundStyle(Color.sky) } }
            }
            .aspectRatio(1, contentMode: .fit)
            .overlay { if let a { Pulse(a: a) } }
        }
        .buttonStyle(.plain).zIndex(a == nil ? 0 : 1)
        .simultaneousGesture(LongPressGesture(minimumDuration: 0.4).onEnded { _ in hold?(s) }, including: hold == nil ? .subviews : .all)
        .accessibilityActions { if let hold { Button("Warn about it") { hold(s) } } }
        .accessibilityAddTraits(picked == s ? .isSelected : [])
        .accessibilityLabel("\(a?.danger.map { "\($0.name), \(a?.sure == true ? "confirmed" : "unconfirmed"), " } ?? "")\(car == s ? "your car, " : "")\(words(s))")
    }
}
func words(_ s: Spot) -> String {
    if s == Spot() { return "where you are" }
    func part(_ n: Int, _ plus: String, _ minus: String) -> String? { n == 0 ? nil : "\(abs(n)) \(abs(n) == 1 ? "square" : "squares") \(n > 0 ? plus : minus)" }
    return [part(s.north, "north", "south"), part(s.east, "east", "west")].compactMap { $0 }.joined(separator: ", ")
}

struct Warn: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var spot: Spot
    let position: Position, streets: Streets
    @State private var danger: Danger?
    /// Picked by hand, if at all.
    @State private var chosen: Bool?
    @State private var looking = false
    @State private var note = ""
    /// Anyone near can help, so at a party that's who hears it. Where a stranger may be a danger, that's for you to pick.
    private var everyone: Bool { chosen ?? (danger == .help && !model.highRisk) }
    /// Help is needed where you are, whatever square was picked on the map.
    private var place: Spot { danger == .help ? Spot() : spot }

    var body: some View {
        let all = model.highRisk ? Danger.allCases : Danger.everyday
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    GoesTo()
                    Text("What do you see?").font(.headline)
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 3), spacing: 8) { ForEach(all.prefix(all.count / 3 * 3), content: tile) }
                    if all.count % 3 > 0 { HStack(spacing: 8) { ForEach(all.suffix(all.count % 3), content: tile) } }
                    if danger == .help { Text("Only nearby phones with Crowdhum get this. It doesn't call emergency services.").font(.subheadline).foregroundStyle(Color.amber) }
                    if position.here == nil {
                        VStack(alignment: .leading, spacing: 8) {
                            Text(position.refused ? "Location is off. Turn it on in Settings, so others know where this is." : "Your location is needed, so others know where this is.")
                            if !position.refused { Button("Use my location") { position.ask() }.buttonStyle(Small()) }
                        }
                        .font(.subheadline).foregroundStyle(Color.amber)
                    }
                    // Picked on the map just before. To look at, not to change: that's done on the map itself.
                    Text("Where?").font(.headline).padding(.top, 8)
                    VStack(spacing: 8) {
                        HStack {
                            Text(place == Spot() ? "Where you are" : words(place) + " of you").font(.body.weight(.semibold))
                            Spacer()
                            if position.here != nil { Button(looking ? "Hide map" : "Show map") { withAnimation { looking.toggle() } }.font(.subheadline.weight(.semibold)).frame(minHeight: 44) }
                        }
                        .frame(minHeight: 44).padding(.horizontal, 14)
                        if looking, let here = position.here {
                            if let on = streets.here(here) {
                                StreetMap(area: on.area, here: here, marks: [:], picked: place, center: 0) { _ in }
                                    .id(on.area.id).frame(height: 260).clipShape(.rect(cornerRadius: 10))
                                    .overlay(alignment: .bottomTrailing) { Text("\u{a9} OpenStreetMap").font(.caption2).foregroundStyle(Color.quiet).padding(6) }
                                    .padding([.horizontal, .bottom], 8)
                            } else { Grid7(marks: [:], picked: place) { _ in }.allowsHitTesting(false).accessibilityHidden(true).padding([.horizontal, .bottom], 8) }
                        }
                    }
                    .padding(.vertical, 4).background(Color.panel, in: .rect(cornerRadius: 14))
                    Text("Who can read it?").font(.headline).padding(.top, 8)
                    choice("People you've met", "Then people they know, if they back it", !everyone) { chosen = false }
                    choice("Everyone nearby", "Strangers too, without your name", everyone) { chosen = true }
                    TextField("Add a detail (shown once confirmed)", text: $note, axis: .vertical).autocorrectionDisabled()
                        .padding(14).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                }
                .padding(16)
            }
            .safeAreaInset(edge: .bottom) { Button(danger == .help ? "Ask for help" : "Send warning", action: send).buttonStyle(Big()).disabled(danger == nil || position.here == nil).padding(16).background(Color.ink) }
            .background(Color.ink)
            // A square we picked stays where it is when we walk on. "Where you are" comes along.
            .onChange(of: position.cell) { was, now in if let was, let now, spot != Spot() { spot = spot.from(now, was: was) } }
            .navigationTitle("Send a warning").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .foregroundStyle(Color.paper)
    }
    private func tile(_ d: Danger) -> some View {
        Button { danger = d } label: {
            VStack(spacing: 6) { Image(systemName: d.icon).font(.title2).frame(height: 28); Text(d.name).font(.footnote.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.8) }
                .padding(.horizontal, 4).frame(maxWidth: .infinity, minHeight: 74).foregroundStyle(danger == d ? Color.onAmber : d == .safe ? .mint : .paper)
                .background(danger == d ? d.fill : .raised, in: .rect(cornerRadius: 12))
        }
        .buttonStyle(.plain).accessibilityAddTraits(danger == d ? .isSelected : [])
    }
    private func choice(_ title: String, _ under: String, _ on: Bool, _ pick: @escaping () -> Void) -> some View {
        Button(action: pick) {
            HStack {
                VStack(alignment: .leading) { Text(title).font(.body.weight(.semibold)); Text(under).font(.subheadline).foregroundStyle(Color.quiet) }
                Spacer()
                Image(systemName: on ? "checkmark.circle.fill" : "circle").foregroundStyle(on ? Color.sky : Color.quiet).font(.title3)
            }
            .padding(14).background(Color.panel, in: .rect(cornerRadius: 14))
        }
        .buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
    }
    private func send() {
        guard let danger, let c = position.here, let at = squareAt(lat: c.latitude, lon: c.longitude, east: Int32(place.east), north: Int32(place.north)) else { return }
        let (note, everyone) = (note, everyone)
        Task { if await model.act({ try $0.warn(danger: danger, at: at, note: note, everyone: everyone) }) != nil { dismiss() } }
    }
}
