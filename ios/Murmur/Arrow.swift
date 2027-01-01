import SwiftUI

/// Points at a place, whichever way the phone is held.
struct Arrow: View {
    @Environment(\.accessibilityReduceMotion) private var reduce
    /// 0 is straight ahead.
    let angle: Double
    /// Kept apart, so it never spins the long way around.
    @State private var turn = 0.0
    var body: some View {
        Image(systemName: "location.north.fill").font(.system(size: 96, weight: .bold)).rotationEffect(.degrees(turn))
            .onAppear { turn = angle }
            .onChange(of: angle) { _, a in
                let d = (a - turn).truncatingRemainder(dividingBy: 360)
                withAnimation(reduce ? nil : .easeOut(duration: 0.25)) { turn += d > 180 ? d - 360 : d < -180 ? d + 360 : d }
            }
            .accessibilityHidden(true)
    }
}

/// How to get somewhere, from where we are.
struct Course {
    let meters: Double, compass: String
    /// None without a compass.
    let angle: Double?
    /// As exact as a phone can tell.
    var far: String { meters < 995 ? "\(Int((meters / 10).rounded()) * 10) m away" : String(format: "%.1f km away", meters / 1000) }
    var said: String { angle == nil ? "It's to the \(compass)." : "Walk the way the arrow points." }
    /// Nil if it's so close that an arrow would only mislead.
    @MainActor init?(to: Place?, off: Double = 0, from p: Position?) {
        guard let to, let p, let here = p.here, let b = bearing(place: to, lat: here.latitude, lon: here.longitude), b.meters > max(20, off, p.off) else { return nil }
        meters = b.meters
        compass = ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"][Int((b.degrees + 22.5) / 45) % 8]
        angle = p.heading.map { b.degrees - $0 }
    }
}

/// The way back to the car.
struct ToCar: View {
    @Environment(Model.self) private var model
    let position: Position, close: () -> Void
    @State private var image: UIImage?
    @State private var large = false
    @State private var leaving = false
    var body: some View {
        let p = model.now.parked, way = Course(to: p?.place, from: position)
        VStack(spacing: 16) {
            Spacer(minLength: 0)
            if let way {
                if let a = way.angle { Arrow(angle: a).foregroundStyle(Color.sky).frame(height: 190) }
                Text(way.far).font(.largeTitle.bold())
                Text(way.said).font(.title3).foregroundStyle(Color.quiet)
            } else {
                Image(systemName: "car.fill").font(.system(size: 72)).foregroundStyle(Color.sky).frame(height: 190).accessibilityHidden(true)
                Text(p?.place == nil ? "Your car" : position.here == nil ? "Finding where you are" : "It's right around here").font(.largeTitle.bold())
                if p?.place == nil { Text("Its place on the map wasn't saved.").foregroundStyle(Color.quiet) }
                else if position.here == nil && !position.asked { Button("Use my location") { position.ask() }.buttonStyle(Small()) }
                else if position.refused { Text("Location is off for Crowdhum. Turn it on in Settings.").foregroundStyle(Color.amber) }
            }
            if let note = p?.note, !note.isEmpty { Text(note).font(.title3.bold()).padding(16).frame(maxWidth: .infinity).background(Color.panel, in: .rect(cornerRadius: 14)) }
            if let image { Button { large = true } label: { Image(uiImage: image).resizable().scaledToFill().frame(height: 150).frame(maxWidth: .infinity).clipShape(.rect(cornerRadius: 14)) }.buttonStyle(.plain).accessibilityLabel("Photo of where you parked") }
            Spacer(minLength: 0)
            Button("Found it") { leaving = true }.buttonStyle(Big())
        }
        .multilineTextAlignment(.center).padding(24).padding(.top, 30).frame(maxWidth: .infinity, maxHeight: .infinity).foregroundStyle(Color.paper).background(Color.ink)
        .overlay(alignment: .topTrailing) { Button(action: close) { Image(systemName: "xmark").font(.headline).frame(width: 44, height: 44).foregroundStyle(Color.paper).background(Color.raised, in: .circle) }.accessibilityLabel("Close").padding(16) }
        .onAppear { position.guiding += 1 }.onDisappear { position.guiding -= 1 }
        .task { image = p?.photo == true ? await model.parkedPhoto().flatMap(UIImage.init(data:)) : nil }
        .onChange(of: model.highRisk) { _, on in if on { close() } }
        .onChange(of: p == nil) { _, gone in if gone { close() } }
        .fullScreenCover(isPresented: $large) { if let image { Whole(image: image) { large = false } } }
        .confirmationDialog("Erase this parking spot?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Erase it", role: .destructive) { Task { await model.act { try $0.unpark() } } }
            Button("Keep it") { close() }
        }
    }
}

/// The way to where someone said to meet.
struct ToSpot: View {
    @Environment(Model.self) private var model
    let place: Place, position: Position, close: () -> Void
    var body: some View {
        let way = Course(to: place, from: position)
        VStack(spacing: 16) {
            Spacer(minLength: 0)
            if let way {
                if let a = way.angle { Arrow(angle: a).foregroundStyle(Color.sky).frame(height: 190) }
                Text(way.far).font(.largeTitle.bold())
                Text(way.said).font(.title3).foregroundStyle(Color.quiet)
            } else {
                Image(systemName: "mappin.and.ellipse").font(.system(size: 72)).foregroundStyle(Color.sky).frame(height: 190).accessibilityHidden(true)
                Text(position.here == nil ? "Finding where you are" : "It's right around here").font(.largeTitle.bold())
                if position.refused { Text("Location is off for Crowdhum. Turn it on in Settings.").foregroundStyle(Color.amber) }
                else if position.here == nil && !position.asked { Button("Use my location") { position.ask() }.buttonStyle(Small()) }
            }
            Spacer(minLength: 0)
            Button("Done", action: close).buttonStyle(Big())
        }
        .multilineTextAlignment(.center).padding(24).padding(.top, 30).frame(maxWidth: .infinity, maxHeight: .infinity).foregroundStyle(Color.paper).background(Color.ink)
        .onAppear { position.guiding += 1 }.onDisappear { position.guiding -= 1 }
        .onChange(of: model.highRisk) { _, on in if on { close() } }
        .onChange(of: model.now.locked) { _, on in if on { close() } }
    }
}

/// Whom to look for.
struct FindWho: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    let chose: (String) -> Void
    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(model.now.contacts) { c in
                        Button { chose(c.code); dismiss() } label: {
                            HStack(spacing: 12) { Who(c: c).padding(.vertical, 6); Text(c.name).font(.headline); Spacer(); if !c.reachable { Text(model.away(c)).font(.subheadline).foregroundStyle(Color.quiet) } }.contentShape(.rect)
                        }
                        .buttonStyle(.plain).disabled(!c.reachable && c.elsewhere == nil)
                    }
                } footer: { Text("They have to say yes each time.") }
            }
            .scrollContentBackground(.hidden).background(Color.ink).navigationTitle("Find someone").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .foregroundStyle(Color.paper)
    }
}
