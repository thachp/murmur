import CoreLocation
import SwiftUI

/// On the map screen: where the car is, or a way to save that. Stays on this phone until it's shared.
struct ParkedCard: View {
    @Environment(Model.self) private var model
    let position: Position
    @State private var saving = UserDefaults.standard.string(forKey: "demo") == "park"
    @State private var image: UIImage?
    @State private var large = false
    @State private var leaving = false
    @State private var going = false

    var body: some View {
        Group {
            if let p = model.now.parked { card(p) }
            else { Button { saving = true } label: { Label("Save where I parked", systemImage: "car.fill").frame(maxWidth: .infinity) }.buttonStyle(Small()) }
        }
        .sheet(isPresented: $saving) { Park(position: position) }
    }
    private func card(_ p: Parked) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                if let image {
                    Button { large = true } label: { Image(uiImage: image).resizable().scaledToFill().frame(width: 56, height: 56).clipShape(.rect(cornerRadius: 10)) }.buttonStyle(.plain).accessibilityLabel("Photo of where you parked")
                } else { Image(systemName: "car.fill").font(.title3).foregroundStyle(Color.ink).frame(width: 44, height: 44).background(Color.paper, in: .circle).accessibilityHidden(true) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(title(p)).font(.headline)
                    if !p.note.isEmpty { Text(p.note) }
                    Text("Parked \(clock(p.at))").font(.subheadline).foregroundStyle(Color.quiet)
                }
                Spacer(minLength: 0)
            }
            HStack(spacing: 8) {
                if p.place != nil { Button("Find it") { going = true }.buttonStyle(Small(fill: .paper, text: .ink)) }
                if !model.now.contacts.isEmpty {
                    Menu {
                        ForEach(model.now.contacts) { c in Button(c.name) { share(c.code, c.name) } }
                        if model.now.contacts.count > 1 { Button("Everyone you've met") { share(nil, "everyone you've met") } }
                    } label: { Text("Share with...") }.buttonStyle(Small())
                }
                Button("Found it") { leaving = true }.buttonStyle(Small())
            }
        }
        .padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Color.panel, in: .rect(cornerRadius: 14))
        .task(id: p) { image = p.photo ? await model.parkedPhoto().flatMap(UIImage.init(data:)) : nil }
        .fullScreenCover(isPresented: $going) { ToCar(position: position) { going = false } }
        .fullScreenCover(isPresented: $large) { if let image { Whole(image: image) { large = false } } }
        .confirmationDialog("Erase this parking spot?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Erase it", role: .destructive) { Task { await model.act { try $0.unpark() } } }
        }
    }
    private func title(_ p: Parked) -> String {
        guard let at = p.place, let here = position.here, let way = wayTo(place: at, lat: here.latitude, lon: here.longitude) else { return "Your car" }
        return "Your car, \(way)"
    }
    private func share(_ code: String?, _ name: String) {
        Task {
            guard let away = await model.act({ try $0.shareParked(to: code) }) else { return }
            model.say(away == 0 ? "Sent to \(name)." : "Sent. Whoever is out of reach gets it if they come near within the hour.")
        }
    }
}

/// Just before walking away from the car.
struct Park: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    let position: Position
    @State private var note = ""
    @State private var shot: Shot?
    @State private var busy = false
    private var ready: Bool { !busy && (position.here != nil || shot != nil || !note.trimmingCharacters(in: .whitespaces).isEmpty) }
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if position.here != nil { Label("Your place on the map is saved with it", systemImage: "location.fill").foregroundStyle(Color.quiet) }
                    else if position.refused { Text("Location is off for Crowdhum, so add a note or a photo.").foregroundStyle(Color.amber) }
                    else if position.asked { Text("Your phone doesn't know where you are yet. Add a note or a photo.").foregroundStyle(Color.amber) }
                    else { Button("Use my location") { position.ask() }.buttonStyle(Small()) }
                    TextField("Level, row or number", text: $note).autocorrectionDisabled()
                        .padding(14).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    if let shot {
                        Image(uiImage: shot.image).resizable().scaledToFill().frame(maxWidth: .infinity).frame(height: 200).clipShape(.rect(cornerRadius: 14)).accessibilityLabel("Photo of where you parked")
                        Button("Remove photo") { self.shot = nil }.foregroundStyle(Color.sky).frame(minHeight: 44)
                    } else { Attach(name: "Add a photo of the sign") { shot = $0 } }
                    Text("In a garage the map can't tell which level you're on. A note or a photo of the sign can. Only this phone has it, until you share it.").font(.subheadline).foregroundStyle(Color.quiet)
                }
                .padding(16)
            }
            .safeAreaInset(edge: .bottom) { Button("Save", action: save).buttonStyle(Big()).disabled(!ready).padding(16).background(Color.ink) }
            .background(Color.ink).navigationTitle("Where you parked").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .foregroundStyle(Color.paper)
    }
    private func save() {
        let place = position.here.map { Place(lat: $0.latitude, lon: $0.longitude) }, note = note, photo = shot?.file
        busy = true
        Task {
            if await model.act({ try $0.park(place: place, note: note, photo: photo) }) != nil { dismiss() }
            busy = false
        }
    }
}
