import AVFoundation
import PhotosUI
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

/// Point something out on the map, for everyone nearby. Straight to the camera, with the words on the same screen.
struct Share: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var spot: Spot
    let position: Position
    @State private var finder = Finder()
    @State private var allowed = AVCaptureDevice.authorizationStatus(for: .video)
    @State private var text = ""
    @State private var shot: Shot?
    @State private var busy = false
    @State private var choosing = false
    @State private var item: PhotosPickerItem?
    @FocusState private var typing: Bool
    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var canShoot: Bool { allowed == .authorized && finder.there }
    var body: some View {
        VStack(spacing: 12) {
            HStack {
                round("xmark", "Close") { dismiss() }
                Spacer()
                Label(spot == Spot() ? "Where you are" : Murmur.words(spot) + " of you", systemImage: "mappin.and.ellipse").font(.subheadline.weight(.semibold)).multilineTextAlignment(.center)
                Spacer()
                if shot == nil, canShoot, finder.both { round("arrow.triangle.2.circlepath.camera", "Switch camera") { finder.flip() } } else { Color.clear.frame(width: 44, height: 44) }
            }
            GoesTo()
            // The usual place for it is behind this screen.
            if let note = model.note { Text(note).font(.subheadline).padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Color.raised, in: .rect(cornerRadius: 14)).onTapGesture { model.note = nil } }
            // All of what will be sent, with nothing cut off at the sides.
            ZStack {
                if let shot { Image(uiImage: shot.image).resizable().scaledToFit().clipShape(.rect(cornerRadius: 18)).accessibilityLabel("Photo to share") }
                else if canShoot { Pane4(finder: finder).aspectRatio(3 / 4, contentMode: .fit).clipShape(.rect(cornerRadius: 18)).accessibilityLabel("Camera") }
                else { Text(allowed == .denied || allowed == .restricted ? "Turn on the camera for Crowdhum in Settings, or choose a photo." : allowed == .authorized ? "No camera here. Choose a photo, or just write something." : "").foregroundStyle(Color.quiet).multilineTextAlignment(.center).padding(30) }
                if busy { ProgressView().controlSize(.large) }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity).onTapGesture { typing = false }
            if position.here == nil { HStack { Text("Your location is needed, so others know where this is.").foregroundStyle(Color.amber); if !position.refused { Button("Use it") { position.ask() }.buttonStyle(Small()) } }.font(.subheadline) }
            TextField("Say something, like: Best peaches, $4", text: $text, axis: .vertical).lineLimit(1...3).focused($typing)
                .padding(14).background(Color.panel, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).stroke(Color.edge) }
            if shot != nil {
                HStack(spacing: 10) {
                    Button("Retake") { shot = nil }.buttonStyle(Big(fill: .raised, text: .paper)).frame(width: 130)
                    Button("Share", action: send).buttonStyle(Big()).disabled(busy || position.here == nil)
                }
            } else {
                ZStack {
                    HStack {
                        round("photo.on.rectangle", "Choose a photo") { choosing = true }
                        Spacer()
                        if !words.isEmpty { Button("Share words only", action: send).buttonStyle(Small(fill: .paper, text: .ink)).disabled(busy || position.here == nil) }
                    }
                    if canShoot { Button(action: take) { Circle().fill(Color.paper).padding(7).overlay { Circle().stroke(Color.paper, lineWidth: 4) }.frame(width: 72, height: 72) }.buttonStyle(.plain).disabled(busy).accessibilityLabel("Take a photo") }
                }
                .frame(minHeight: 72)
            }
            Text("Everyone nearby can see this for up to 3 hours. You can't take it back. Your name isn't on it, but a photo can show who you are.").font(.footnote).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
        }
        .padding(.horizontal, 16).padding(.vertical, 8).foregroundStyle(Color.paper).background(Color.ink)
        .task { if allowed == .notDetermined { _ = await AVCaptureDevice.requestAccess(for: .video); allowed = AVCaptureDevice.authorizationStatus(for: .video) } }
        .photosPicker(isPresented: $choosing, selection: $item, matching: .images)
        .onChange(of: item) { _, i in
            guard let i else { return }
            item = nil
            Task { await use(try? await i.loadTransferable(type: Data.self)) }
        }
        // The square stays where it is when we walk on. "Where you are" comes along.
        .onChange(of: position.cell) { was, now in if let was, let now, spot != Spot() { spot = spot.from(now, was: was) } }
    }
    private func round(_ icon: String, _ name: String, _ go: @escaping () -> Void) -> some View {
        Button(action: go) { Image(systemName: icon).font(.headline).frame(width: 44, height: 44).background(Color.raised, in: .circle) }.buttonStyle(.plain).accessibilityLabel(name)
    }
    private func take() {
        busy = true
        finder.take { d in Task { await use(d) } }
    }
    private func use(_ file: Data?) async {
        busy = true
        defer { busy = false }
        let most = Int(maxPinPhoto())
        guard let file, let s = await Task.detached(operation: { shrink(file, most: most) }).value else { return model.say("That photo can't be used. Try another.") }
        shot = s
    }
    private func send() {
        guard let c = position.here, let at = squareAt(lat: c.latitude, lon: c.longitude, east: Int32(spot.east), north: Int32(spot.north)) else { return }
        let (text, photo) = (words, shot?.file)
        busy = true
        Task {
            if await model.act({ try $0.pin(text: text, at: at, jpeg: photo) }) != nil { model.say("Shared with everyone nearby."); dismiss() }
            busy = false
        }
    }
}

/// The camera for that. What it takes is never saved on the phone.
final class Finder: NSObject, AVCapturePhotoCaptureDelegate {
    let session = AVCaptureSession()
    private let out = AVCapturePhotoOutput()
    private let queue = DispatchQueue(label: "finder")
    private var back = true
    private var turn: AVCaptureDevice.RotationCoordinator?
    private var done: ((Data?) -> Void)?
    private static func lens(_ back: Bool) -> AVCaptureDevice? { .default(.builtInWideAngleCamera, for: .video, position: back ? .back : .front) }
    let there = lens(true) != nil || lens(false) != nil
    let both = lens(true) != nil && lens(false) != nil
    func start() {
        if session.inputs.isEmpty { set() }
        let s = session
        queue.async { s.startRunning() }
    }
    func stop() { let s = session; queue.async { s.stopRunning() } }
    func flip() { back.toggle(); set() }
    private func set() {
        guard let cam = Self.lens(back) ?? Self.lens(!back), let input = try? AVCaptureDeviceInput(device: cam) else { return }
        session.beginConfiguration()
        session.sessionPreset = .photo
        session.inputs.forEach(session.removeInput)
        if session.canAddInput(input) { session.addInput(input) }
        if session.outputs.isEmpty, session.canAddOutput(out) { session.addOutput(out) }
        session.commitConfiguration()
        turn = .init(device: cam, previewLayer: nil)
    }
    func take(_ done: @escaping (Data?) -> Void) {
        guard session.isRunning, let c = out.connection(with: .video), self.done == nil else { return done(nil) }
        if let a = turn?.videoRotationAngleForHorizonLevelCapture, c.isVideoRotationAngleSupported(a) { c.videoRotationAngle = a }
        self.done = done
        out.capturePhoto(with: AVCapturePhotoSettings(), delegate: self)
    }
    func photoOutput(_ o: AVCapturePhotoOutput, didFinishProcessingPhoto p: AVCapturePhoto, error: Error?) {
        let d = error == nil ? p.fileDataRepresentation() : nil
        DispatchQueue.main.async { self.done?(d); self.done = nil }
    }
}
private struct Pane4: UIViewRepresentable {
    let finder: Finder
    final class Pane: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var finder: Finder?
        override func didMoveToWindow() { super.didMoveToWindow(); if window == nil { finder?.stop() } else { finder?.start() } }
    }
    func makeUIView(context: Context) -> Pane {
        let p = Pane()
        p.finder = finder
        if let l = p.layer as? AVCaptureVideoPreviewLayer { l.session = finder.session; l.videoGravity = .resizeAspect }
        return p
    }
    func updateUIView(_ p: Pane, context: Context) {}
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
