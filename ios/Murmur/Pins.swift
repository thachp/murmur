import SwiftUI

extension Model {
    /// What people point out on the map. Strangers can, so it goes with the public chat.
    var pins: [Pin] { publicOn && !highRisk ? now.pins : [] }
    /// The photo with a pin, once all of it is here.
    func shot(of p: Pin) async -> UIImage? {
        guard let f = p.photo, f.have == f.of else { return nil }
        if let i = pinShots[p.id] { return i }
        guard let d = await pinPhoto(p.id), let i = UIImage(data: d) else { return nil }
        pinShots[p.id] = i
        return i
    }
    /// Those still on the map get their photo, and the others lose it.
    func fillPins() async {
        let all = pins
        pinShots = pinShots.filter { s in all.contains { $0.id == s.key } }
        for p in all { _ = await shot(of: p) }
    }
}

/// Something nice at a place, and who pointed it out.
struct PinCard: View {
    @Environment(Model.self) private var model
    let p: Pin, away: Away?
    @State private var large = false
    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            if let f = p.photo {
                if let i = model.pinShots[p.id] {
                    Button { large = true } label: { Image(uiImage: i).resizable().scaledToFill().frame(width: 84, height: 84).clipShape(.rect(cornerRadius: 12)) }.buttonStyle(.plain).accessibilityLabel("Photo, open it")
                } else {
                    VStack(spacing: 6) { if f.lost { Image(systemName: "photo.badge.exclamationmark"); Text("Didn't arrive") } else { ProgressView(value: Double(f.have), total: Double(max(1, f.of))).tint(.lilac).frame(width: 52); Text("Arriving") } }
                        .font(.caption).foregroundStyle(Color.quiet).frame(width: 84, height: 84).background(Color.raised, in: .rect(cornerRadius: 12))
                }
            } else { Image(systemName: "star.fill").font(.system(size: 18, weight: .semibold)).foregroundStyle(Color.lilac).frame(width: 46, height: 46).background(Color.lilac.opacity(0.16), in: .circle).accessibilityHidden(true) }
            VStack(alignment: .leading, spacing: 4) {
                if !p.text.isEmpty { Text(p.text).font(.headline) }
                Text(away.map { $0.words == "here" ? "Right here" : $0.words } ?? "Place unknown").font(.subheadline.weight(.semibold))
                Text("\(p.mine ? "Shared by you" : p.from), \(ago(p.at))").font(.subheadline).foregroundStyle(Color.quiet)
                if let f = p.photo, f.sending > 0 { Text("Sending. Keep Crowdhum open for a moment.").font(.footnote).foregroundStyle(Color.quiet) }
            }
            Spacer(minLength: 0)
            Menu {
                Button("Hide this", systemImage: "eye.slash") { hide(all: false) }
                if !p.mine { Button("Hide everything from \(p.from)", systemImage: "person.slash", role: .destructive) { hide(all: true) } }
            } label: { Image(systemName: "ellipsis").foregroundStyle(Color.quiet).frame(width: 44, height: 44) }.accessibilityLabel("More about this")
        }
        .padding(14).background(Color.panel, in: .rect(cornerRadius: 16)).overlay { RoundedRectangle(cornerRadius: 16).stroke(Color.lilac.opacity(0.5)) }
        .fullScreenCover(isPresented: $large) { if let i = model.pinShots[p.id] { Whole(image: i) { large = false } } }
    }
    private func hide(all: Bool) {
        Task { await model.act { try $0.hidePin(id: p.id, all: all) } }
    }
}

/// Point something out on the map, for everyone nearby.
struct Share: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var spot: Spot
    let position: Position
    @State private var text = ""
    @State private var shot: Shot?
    @State private var busy = false
    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    GoesTo()
                    Label(spot == Spot() ? "Where you are" : Murmur.words(spot) + " of you", systemImage: "mappin.and.ellipse").font(.body.weight(.semibold))
                    if let shot {
                        Image(uiImage: shot.image).resizable().scaledToFill().frame(maxWidth: .infinity).frame(height: 220).clipShape(.rect(cornerRadius: 14)).accessibilityLabel("Photo to share")
                        Button("Remove photo") { self.shot = nil }.foregroundStyle(Color.sky).frame(minHeight: 44)
                    } else { Attach(name: "Add a photo", most: Int(maxPinPhoto())) { shot = $0 } }
                    TextField("Like: Best peaches, $4", text: $text, axis: .vertical).lineLimit(1...3)
                        .padding(14).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
                    Text("Anyone nearby can see this for up to 3 hours, strangers too. You can't take it back. Your name isn't on it, but a photo can show who you are and where you were.").font(.subheadline).foregroundStyle(Color.quiet)
                }
                .padding(16)
            }
            .safeAreaInset(edge: .bottom) { Button("Share with everyone nearby", action: send).buttonStyle(Big()).disabled(busy || position.here == nil || words.isEmpty && shot == nil).padding(16).background(Color.ink) }
            .background(Color.ink).navigationTitle("Share something").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
            // The square stays where it is when we walk on. "Where you are" comes along.
            .onChange(of: position.cell) { was, now in if let was, let now, spot != Spot() { spot = spot.from(now, was: was) } }
        }
        .foregroundStyle(Color.paper)
    }
    private func send() {
        guard let c = position.here, let at = squareAt(lat: c.latitude, lon: c.longitude, east: Int32(spot.east), north: Int32(spot.north)) else { return }
        let (text, photo) = (words, shot?.file)
        busy = true
        Task {
            if await model.act({ try $0.pin(text: text, at: at, jpeg: photo) }) != nil { dismiss() }
            busy = false
        }
    }
}

/// How a pin looks on the map: round, so nobody takes it for a warning. `more`: how many others are in the same place.
func pinImage(_ photo: UIImage?, more: Int) -> UIImage {
    let side = 50.0, f = UIGraphicsImageRendererFormat()
    f.scale = 3
    return UIGraphicsImageRenderer(size: .init(width: side + 8, height: side + 8), format: f).image { _ in
        let box = CGRect(x: 4, y: 4, width: side, height: side), lilac = UIColor(Color.lilac), ink = UIColor(Color.ink)
        ink.setFill(); UIBezierPath(ovalIn: box.insetBy(dx: -2, dy: -2)).fill()
        lilac.setFill(); UIBezierPath(ovalIn: box).fill()
        func write(_ t: String, _ size: CGFloat, in r: CGRect) {
            let s = NSAttributedString(string: t, attributes: [.font: UIFont.systemFont(ofSize: size, weight: .bold), .foregroundColor: ink]), z = s.size()
            s.draw(at: .init(x: r.midX - z.width / 2, y: r.midY - z.height / 2))
        }
        if let photo {
            let c = UIGraphicsGetCurrentContext(), inner = box.insetBy(dx: 3, dy: 3), k = max(inner.width / photo.size.width, inner.height / photo.size.height)
            c?.saveGState()
            UIBezierPath(ovalIn: inner).addClip()
            photo.draw(in: CGRect(x: inner.midX - photo.size.width * k / 2, y: inner.midY - photo.size.height * k / 2, width: photo.size.width * k, height: photo.size.height * k))
            c?.restoreGState()
        } else { write("\u{2605}", 24, in: box) }
        if more > 0 {
            let r = CGRect(x: side - 14, y: 0, width: 22, height: 22)
            ink.setFill(); UIBezierPath(ovalIn: r).fill()
            lilac.setFill(); UIBezierPath(ovalIn: r.insetBy(dx: 2, dy: 2)).fill()
            write("\(more + 1)", 12, in: r)
        }
    }
}
