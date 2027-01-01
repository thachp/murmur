import AVFoundation
import PhotosUI
import SwiftUI

extension Model {
    /// What people point out on the map. From strangers, only with the public chat on.
    var pins: [Pin] { highRisk ? [] : now.pins.filter { $0.met || publicOn } }
    /// One from someone we've met that we haven't looked at.
    var newPin: Bool { now.newPin && !highRisk }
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

extension Pin {
    /// From people we've met, or from anyone.
    var color: Color { met ? .sky : .lilac }
}

private func place(_ away: Away?) -> String { away.map { $0.words == "here" ? "Right here" : $0.words } ?? "Place unknown" }
private func credit(_ p: Pin) -> String { "\(!p.mine ? p.from : p.met ? "You, to people you've met" : "You, to everyone nearby"), \(ago(p.at))" }

/// Something nice at a place, and who pointed it out. A tap opens its page.
struct PinCard: View {
    @Environment(Model.self) private var model
    let p: Pin, away: Away?
    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            if let f = p.photo {
                if let i = model.pinShots[p.id] {
                    Image(uiImage: i).resizable().scaledToFill().frame(width: 84, height: 84).clipShape(.rect(cornerRadius: 12)).accessibilityLabel("Photo")
                } else {
                    VStack(spacing: 6) { if f.lost { Image(systemName: "photo.badge.exclamationmark"); Text("Didn't arrive") } else { ProgressView(value: Double(f.have), total: Double(max(1, f.of))).tint(p.color).frame(width: 52); Text("Arriving") } }
                        .font(.caption).foregroundStyle(Color.quiet).frame(width: 84, height: 84).background(Color.raised, in: .rect(cornerRadius: 12))
                }
            } else { Image(systemName: "star.fill").font(.system(size: 18, weight: .semibold)).foregroundStyle(p.color).frame(width: 46, height: 46).background(p.color.opacity(0.16), in: .circle).accessibilityHidden(true) }
            VStack(alignment: .leading, spacing: 4) {
                if !p.text.isEmpty { Text(p.text).font(.headline) }
                Text(place(away)).font(.subheadline.weight(.semibold))
                Text(credit(p)).font(.subheadline).foregroundStyle(Color.quiet)
                if let f = p.photo, f.sending > 0 { Text("Sending. Keep Crowdhum open for a moment.").font(.footnote).foregroundStyle(Color.quiet) }
                HStack(spacing: 8) {
                    if !p.reacts.isEmpty { Chips(reacts: p.reacts).accessibilityElement().accessibilityLabel(aloud(p.reacts)) }
                    Label(p.notes.isEmpty ? "Comment" : !p.reacts.isEmpty ? "\(p.notes.count)" : p.notes.count == 1 ? "1 comment" : "\(p.notes.count) comments", systemImage: "bubble.left").font(.subheadline.weight(.semibold)).foregroundStyle(p.color).lineLimit(1).fixedSize()
                        .accessibilityLabel(p.notes.isEmpty ? "Comment" : p.notes.count == 1 ? "1 comment" : "\(p.notes.count) comments")
                }
                .padding(.top, 4)
            }
            Spacer(minLength: 0)
            PinMenu(p: p)
        }
        .padding(14).background(Color.panel, in: .rect(cornerRadius: 16)).overlay { RoundedRectangle(cornerRadius: 16).stroke(p.color.opacity(0.5)) }
        .contentShape(.rect(cornerRadius: 16)).onTapGesture { model.pinOpen = p.id }
        .accessibilityAction(named: "Open") { model.pinOpen = p.id }
    }
}
/// The same in the chat with everyone we've met, so it isn't missed by those who don't look at the map.
struct PinLine: View {
    @Environment(Model.self) private var model
    let p: Pin, away: Away?
    var body: some View {
        Button { model.pinOpen = p.id } label: {
            HStack(spacing: 12) {
                if let i = model.pinShots[p.id] { Image(uiImage: i).resizable().scaledToFill().frame(width: 52, height: 52).clipShape(.rect(cornerRadius: 10)) }
                else { Image(systemName: p.photo == nil ? "star.fill" : "photo").foregroundStyle(p.color).frame(width: 52, height: 52).background(p.color.opacity(0.16), in: .rect(cornerRadius: 10)) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(p.mine ? "You shared a pin" : "\(p.from) shared a pin").font(.footnote.weight(.semibold)).foregroundStyle(p.color)
                    if !p.text.isEmpty { Text(p.text).font(.headline).multilineTextAlignment(.leading).lineLimit(2) }
                    Text(place(away) + (p.notes.isEmpty ? "" : p.notes.count == 1 ? ", 1 comment" : ", \(p.notes.count) comments")).font(.subheadline).foregroundStyle(Color.quiet)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(Color.quiet)
            }
            .padding(12).background(Color.panel, in: .rect(cornerRadius: 14)).contentShape(.rect(cornerRadius: 14))
        }
        .buttonStyle(.plain).accessibilityElement(children: .combine)
    }
}
private struct PinMenu: View {
    @Environment(Model.self) private var model
    @State private var report: Report?
    let p: Pin
    var body: some View {
        Menu {
            Button("Hide this", systemImage: "eye.slash") { hide(all: false) }
            if !p.mine, !p.met { Button("Hide everything from \(p.from)", systemImage: "person.slash", role: .destructive) { hide(all: true) } }
            if !p.mine { Button("Report", systemImage: "exclamationmark.bubble", role: .destructive) { report = Report(what: "pin", from: p.from, text: p.text, at: p.at, hide: p.met ? nil : { await model.act { try $0.hidePin(id: p.id, all: true) } }) } }
        } label: { Image(systemName: "ellipsis").foregroundStyle(Color.quiet).frame(width: 44, height: 44) }.accessibilityLabel("More about this").reporting($report)
    }
    private func hide(all: Bool) { Task { await model.act { try $0.hidePin(id: p.id, all: all) } } }
}

/// All about one pin, and what people say about it. Whoever can see the pin can see that too.
struct PinPage: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    let id: String, position: Position
    @State private var large = false
    @State private var picking = false
    @State private var report: Report?
    @State private var text = ""
    @State private var busy = false
    @FocusState private var typing: Bool
    private var pin: Pin? { model.pins.first { $0.id == id } }
    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    var body: some View {
        VStack(spacing: 0) {
            if let p = pin {
                HStack {
                    Button { dismiss() } label: { Image(systemName: "xmark").font(.headline).frame(width: 44, height: 44).background(Color.raised, in: .circle) }.buttonStyle(.plain).accessibilityLabel("Close")
                    Spacer()
                    Label(p.met ? "People you've met" : "Everyone nearby", systemImage: p.met ? "person.2.fill" : "globe").font(.subheadline.weight(.semibold)).foregroundStyle(p.color)
                    Spacer()
                    PinMenu(p: p)
                }
                .padding(.horizontal, 16).padding(.vertical, 8)
                ScrollViewReader { to in
                    ScrollView { about(p).padding(16) }
                        .scrollDismissesKeyboard(.interactively)
                        .onChange(of: p.notes.count) { was, now in if now > was, p.notes.last?.mine == true { withAnimation { to.scrollTo("end", anchor: .bottom) } } }
                }
                // The usual place for it is behind this page.
                if let note = model.note { Text(note).font(.subheadline).padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Color.raised, in: .rect(cornerRadius: 14)).padding(.horizontal, 12).onTapGesture { model.note = nil } }
                write(p)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity).foregroundStyle(Color.paper).background(Color.ink)
        // Hidden, or its 3 hours are over.
        .onChange(of: pin == nil, initial: true) { _, gone in if gone { dismiss() } }
        .reporting($report)
        .fullScreenCover(isPresented: $large) { if let i = model.pinShots[id] { Whole(image: i) { large = false } } }
    }
    private func about(_ p: Pin) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            if let f = p.photo {
                if let i = model.pinShots[p.id] {
                    Button { large = true } label: { Image(uiImage: i).resizable().scaledToFit().frame(maxHeight: 420).clipShape(.rect(cornerRadius: 18)).frame(maxWidth: .infinity) }.buttonStyle(.plain).accessibilityLabel("Photo, make it large")
                } else {
                    VStack(spacing: 10) { if f.lost { Image(systemName: "photo.badge.exclamationmark").font(.title2); Text("The photo didn't arrive") } else { ProgressView(value: Double(f.have), total: Double(max(1, f.of))).tint(p.color).frame(width: 120); Text("The photo is arriving") } }
                        .font(.subheadline).foregroundStyle(Color.quiet).frame(maxWidth: .infinity, minHeight: 180).background(Color.panel, in: .rect(cornerRadius: 18))
                }
            }
            VStack(alignment: .leading, spacing: 4) {
                if !p.text.isEmpty { Text(p.text).font(.title2.bold()) }
                Label(place(position.away(p.square)), systemImage: "mappin.and.ellipse").font(.headline)
                Text(credit(p)).font(.subheadline).foregroundStyle(Color.quiet)
                if let f = p.photo, f.sending > 0 { Text("Sending. Keep Crowdhum open for a moment.").font(.footnote).foregroundStyle(Color.quiet) }
            }
            HStack(spacing: 8) {
                Button { picking = true } label: { Image(systemName: "face.smiling").font(.title3).foregroundStyle(Color.quiet).frame(width: 44, height: 44).background(Color.raised, in: .circle) }
                    .buttonStyle(.plain).accessibilityLabel("React").accessibilityValue(aloud(p.reacts))
                    .popover(isPresented: $picking) { Faces(id: p.id, reacts: p.reacts) { picking = false }.frame(width: 302).foregroundStyle(Color.paper).background(Color.raised).presentationCompactAdaptation(.popover) }
                if !p.reacts.isEmpty { Button { picking = true } label: { Chips(reacts: p.reacts).frame(minHeight: 44) }.buttonStyle(.plain).accessibilityHidden(true) }
            }
            Divider().overlay(Color.edge)
            if p.notes.isEmpty { Text("No comments yet").foregroundStyle(Color.quiet) }
            ForEach(p.notes, id: \.id) { n in
                VStack(alignment: .leading, spacing: 2) {
                    Text("\(Text(n.mine ? "You" : n.from).fontWeight(.semibold).foregroundStyle(n.mine ? Color.paper : p.color))  \(Text(ago(n.at)).foregroundStyle(Color.quiet))").font(.subheadline)
                    Text(n.text)
                }
                .frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect).accessibilityElement(children: .combine)
                .contextMenu { if !n.mine {
                    Button("Report", systemImage: "exclamationmark.bubble") { report = Report(what: "comment", from: n.from, text: n.text, at: n.at, hide: p.met ? nil : { await model.act { try $0.hideNote(id: n.id) } }) }
                    Button(p.met ? "Hide this comment" : "Hide everything from \(n.from)", systemImage: "eye.slash", role: .destructive) { Task { await model.act { try $0.hideNote(id: n.id) } } } } }
            }
            Color.clear.frame(height: 1).id("end")
        }
    }
    private func write(_ p: Pin) -> some View {
        HStack(alignment: .bottom, spacing: 4) {
            TextField(p.met ? "Comment, for people you've met" : "Comment, for everyone nearby", text: $text, axis: .vertical).autocorrectionDisabled().lineLimit(1...4).focused($typing).padding(.vertical, 13).padding(.leading, 16)
            Button(action: send) { Group { if busy { ProgressView().tint(Color.ink) } else { Image(systemName: "arrow.up").font(.subheadline.bold()) } }.frame(width: 32, height: 32).foregroundStyle(Color.ink).background(p.color, in: .circle).frame(width: 44, height: 48).contentShape(.rect) }
                .buttonStyle(.plain).accessibilityLabel("Send").disabled(words.isEmpty || busy).opacity(words.isEmpty ? 0.4 : 1)
        }
        .background(Color.panel, in: .rect(cornerRadius: 24)).overlay { RoundedRectangle(cornerRadius: 24).stroke(Color.edge) }.padding(12)
    }
    private func send() {
        let (t, was) = (words, text)
        busy = true
        Task {
            // Unless they went on writing meanwhile.
            if let away = await model.act({ try $0.comment(pin: id, text: t) }) {
                if text == was { text = "" }
                if away > 0 { model.say("\(away) of the people you've met can't be reached now, and get it if they come near within the hour.") }
            }
            busy = false
        }
    }
}

/// Point something out on the map, for people we've met or everyone nearby. Straight to the camera, with the words on the same screen.
struct Share: View {
    @Environment(Model.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var spot: Spot
    let position: Position
    @State private var finder = Finder()
    @State private var allowed = AVCaptureDevice.authorizationStatus(for: .video)
    @State private var text = ""
    /// As it goes to people we've met, and smaller for everyone, as every phone around carries that.
    @State private var shots: (met: Shot, all: Shot)?
    /// To strangers too. None: still to be picked.
    @State private var everyone: Bool?
    /// Strangers are off until asked for.
    @State private var opening = false
    @State private var busy = false
    @State private var choosing = false
    @State private var item: PhotosPickerItem?
    @FocusState private var typing: Bool
    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var shot: Shot? { everyone == true ? shots?.all : shots?.met }
    private var ready: Bool { !busy && position.here != nil && everyone != nil }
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
            HStack(spacing: 8) {
                audience("People you've met", "person.2.fill", false).disabled(model.now.contacts.isEmpty).opacity(model.now.contacts.isEmpty ? 0.4 : 1)
                audience("Everyone nearby", "globe", true)
            }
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
                    Button("Retake") { shots = nil }.buttonStyle(Big(fill: .raised, text: .paper)).frame(width: 130)
                    Button("Share", action: send).buttonStyle(Big()).disabled(!ready)
                }
            } else {
                ZStack {
                    HStack {
                        round("photo.on.rectangle", "Choose a photo") { choosing = true }
                        Spacer()
                        if !words.isEmpty { Button("Share words only", action: send).buttonStyle(Small(fill: .paper, text: .ink)).disabled(!ready) }
                    }
                    if canShoot { Button(action: take) { Circle().fill(Color.paper).padding(7).overlay { Circle().stroke(Color.paper, lineWidth: 4) }.frame(width: 72, height: 72) }.buttonStyle(.plain).disabled(busy).accessibilityLabel("Take a photo") }
                }
                .frame(minHeight: 72)
            }
            Text(everyone == nil ? "You haven't met anyone yet. Meet someone first, or share with everyone nearby." : everyone == true ? "Everyone nearby can see this for up to 3 hours. You can't take it back. Your name isn't on it, but a photo can show who you are." : "Only people you've met can see this, with your name on it, for up to 3 hours. You can't take it back.").font(.footnote).foregroundStyle(Color.quiet).multilineTextAlignment(.center)
        }
        .padding(.horizontal, 16).padding(.vertical, 8).foregroundStyle(Color.paper).background(Color.ink)
        .onAppear { everyone = !model.now.contacts.isEmpty ? false : model.publicOn ? true : nil }
        .confirmationDialog("Share with everyone nearby?", isPresented: $opening, titleVisibility: .visible) { Button("Turn on Public") { model.publicOn = true; everyone = true } } message: { Text("This goes with the public chat: strangers see what you share, and you see what they do. You can turn that off in Settings.") }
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
    private func audience(_ name: String, _ icon: String, _ all: Bool) -> some View {
        let on = everyone == all, color = all ? Color.lilac : .sky
        return Button { if all, !model.publicOn { opening = true } else { everyone = all } } label: {
            Label(name, systemImage: icon).font(.subheadline.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.8).padding(.horizontal, 8).frame(maxWidth: .infinity, minHeight: 44)
                .foregroundStyle(on ? Color.ink : .paper).background(on ? color : .raised, in: .capsule)
        }
        .buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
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
        let (most, less) = (Int(maxPhoto()), Int(maxPinPhoto()))
        guard let file, let s = await Task.detached(operation: { shrink(file, most: most).flatMap { a in shrink(file, most: less).map { (met: a, all: $0) } } }).value else { return model.say("That photo can't be used. Try another.") }
        shots = s
    }
    private func send() {
        guard let all = everyone, let c = position.here, let at = squareAt(lat: c.latitude, lon: c.longitude, east: Int32(spot.east), north: Int32(spot.north)) else { return }
        let (text, photo) = (words, shot?.file)
        busy = true
        Task {
            if let away = await model.act({ try $0.pin(text: text, at: at, jpeg: photo, everyone: all) }) {
                model.say(all ? "Shared with everyone nearby." : away == 0 ? "Shared with the people you've met." : "Shared. \(away) of them can't be reached now, and get it if they come near within the hour.")
                dismiss()
            }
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

/// How a pin looks on the map: round, so nobody takes it for a warning. `name`: under it, for someone we've met. `more`: how many others are in the same place.
func pinImage(_ photo: UIImage?, color: Color, name: String, more: Int) -> UIImage {
    let side = 50.0, f = UIGraphicsImageRendererFormat()
    f.scale = 3
    let label = NSAttributedString(string: name.count > 12 ? name.prefix(11) + "\u{2026}" : name, attributes: [.font: UIFont.systemFont(ofSize: 12, weight: .bold), .foregroundColor: UIColor(Color.paper)])
    let wide = max(side + 8, name.isEmpty ? 0 : label.size().width + 16)
    return UIGraphicsImageRenderer(size: .init(width: wide, height: side + 8 + (name.isEmpty ? 0 : 20)), format: f).image { _ in
        let box = CGRect(x: (wide - side) / 2, y: 4, width: side, height: side), lilac = UIColor(color), ink = UIColor(Color.ink)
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
        if !name.isEmpty {
            let z = label.size(), r = CGRect(x: (wide - z.width) / 2 - 7, y: side + 8, width: z.width + 14, height: 19)
            ink.withAlphaComponent(0.85).setFill(); UIBezierPath(roundedRect: r, cornerRadius: 9.5).fill()
            label.draw(at: .init(x: r.midX - z.width / 2, y: r.midY - z.height / 2))
        }
        if more > 0 {
            let r = CGRect(x: box.maxX - 18, y: 0, width: 22, height: 22)
            ink.setFill(); UIBezierPath(ovalIn: r).fill()
            lilac.setFill(); UIBezierPath(ovalIn: r.insetBy(dx: 2, dy: 2)).fill()
            write("\(more + 1)", 12, in: r)
        }
    }
}
