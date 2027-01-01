import AVFoundation
import ImageIO
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// A photo or video about to be sent, already as small as it will travel. `image`: of a video, its first picture.
struct Shot: Equatable {
    let file: Data, image: UIImage
    var video = false
    /// It was longer than what gets sent.
    var cut = false
}

/// Drawn anew at a small size, so nothing else in the file comes along. The core strips it again.
func shrink(_ file: Data, most: Int = Int(maxPhoto())) -> Shot? {
    guard let from = CGImageSourceCreateWithData(file as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
    for (side, quality) in [(960, 0.5), (800, 0.45), (800, 0.3), (640, 0.4), (640, 0.25), (480, 0.3), (360, 0.3), (240, 0.2)] {
        guard let small = thumbnail(from, side) else { return nil }
        let f = UIGraphicsImageRendererFormat()
        (f.scale, f.opaque, f.preferredRange) = (1, true, .standard)
        let size = CGSize(width: small.width, height: small.height)
        let image = UIGraphicsImageRenderer(size: size, format: f).image { _ in UIImage(cgImage: small).draw(in: CGRect(origin: .zero, size: size)) }
        if let d = image.jpegData(compressionQuality: quality), d.count <= most { return Shot(file: d, image: image) }
    }
    return nil
}
private func thumbnail(_ from: CGImageSource, _ side: Int) -> CGImage? {
    CGImageSourceCreateThumbnailAtIndex(from, 0, [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: side] as CFDictionary)
}

/// The button in the text box.
struct Attach: View {
    @Environment(Model.self) private var model
    /// Written out, where it isn't in a text box. Only photos there.
    var name: String?
    /// Most bytes, if not as much as to someone we've met.
    var most = Int(maxPhoto())
    let took: (Shot) -> Void
    @State private var choosing = false
    /// One value for both, or the camera opens with what was chosen the time before.
    private enum Camera: String, Identifiable { case photo, film; var id: Self { self } }
    @State private var camera: Camera?
    @State private var item: PhotosPickerItem?
    @State private var busy = false
    var body: some View {
        Menu {
            if UIImagePickerController.isSourceTypeAvailable(.camera) { Button("Take a photo", systemImage: "camera") { snap(film: false) } }
            if name == nil, UIImagePickerController.isSourceTypeAvailable(.camera) { Button("Record \(videoSeconds()) seconds", systemImage: "video") { snap(film: true) } }
            Button(name == nil ? "Choose a photo or video" : "Choose a photo", systemImage: "photo.on.rectangle") { choosing = true }
        } label: {
            if let name { Label(busy ? "One moment..." : name, systemImage: "camera.fill").font(.subheadline.weight(.semibold)).padding(.horizontal, 16).frame(maxWidth: .infinity, minHeight: 48).foregroundStyle(Color.paper).background(Color.raised, in: .rect(cornerRadius: 12)) }
            else { Group { if busy { ProgressView() } else { Image(systemName: "photo").font(.title3) } }.frame(width: 40, height: 48).foregroundStyle(Color.quiet).contentShape(.rect) }
        }
        .disabled(busy).accessibilityLabel(name ?? "Send a photo or video")
        .photosPicker(isPresented: $choosing, selection: $item, matching: name == nil ? .any(of: [.images, .videos]) : .images)
        .onChange(of: item) { _, i in
            guard let i else { return }
            item = nil
            if i.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) { Task { await use(film: { try? await i.loadTransferable(type: Picked.self)?.at }) } }
            else { Task { await use { try? await i.loadTransferable(type: Data.self) } } }
        }
        .fullScreenCover(item: $camera) { kind in
            Shutter(film: kind == .film) { image, film in
                camera = nil
                if let film { Task { await use(film: { film }) } }
                else if let image { Task { await use { image.jpegData(compressionQuality: 0.9) } } }
            }
            .ignoresSafeArea()
        }
    }
    private func snap(film: Bool) {
        Task {
            if await AVCaptureDevice.requestAccess(for: .video) { camera = film ? .film : .photo } else { model.say("Turn on the camera for Crowdhum in Settings.") }
        }
    }
    private func use(_ load: @escaping () async -> Data?) async {
        busy = true
        defer { busy = false }
        let most = most
        guard let d = await load(), let s = await Task.detached(operation: { shrink(d, most: most) }).value else { return model.say("That photo can't be used. Try another.") }
        took(s)
    }
    private func use(film: @escaping () async -> URL?) async {
        busy = true
        defer { busy = false }
        let at = await film()
        defer { if let at { try? FileManager.default.removeItem(at: at) } }
        let most = Double(videoSeconds())
        guard let at, let d = await squeeze(at, most: Int(maxVideo()), seconds: most), let image = await Film(d).first() else { return model.say("That video can't be used. Try another.") }
        let length = (try? await AVURLAsset(url: at).load(.duration).seconds) ?? 0
        took(Shot(file: d, image: image, video: true, cut: length > most + 0.5))
    }
}

/// The system's camera. What it takes isn't saved on the phone.
private struct Shutter: UIViewControllerRepresentable {
    let film: Bool, done: (UIImage?, URL?) -> Void
    func makeUIViewController(context: Context) -> UIImagePickerController {
        let c = UIImagePickerController()
        c.sourceType = .camera
        if film { (c.mediaTypes, c.cameraCaptureMode, c.videoMaximumDuration, c.videoQuality) = ([UTType.movie.identifier], .video, TimeInterval(videoSeconds()), .typeMedium) }
        c.delegate = context.coordinator
        return c
    }
    func updateUIViewController(_ c: UIImagePickerController, context: Context) {}
    func makeCoordinator() -> Hand { Hand(done: done) }
    final class Hand: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (UIImage?, URL?) -> Void
        init(done: @escaping (UIImage?, URL?) -> Void) { self.done = done }
        func imagePickerController(_ c: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) { done(info[.originalImage] as? UIImage, info[.mediaURL] as? URL) }
        func imagePickerControllerDidCancel(_ c: UIImagePickerController) { done(nil, nil) }
    }
}

/// A photo or video in the chat, or how much of it is here.
struct Picture: View {
    @Environment(Model.self) private var model
    let line: Line, photo: Photo
    @State private var image: UIImage?
    @State private var film: Film?
    @State private var broken = false
    @State private var large = false
    private var here: Bool { photo.have == photo.of }
    private func fit(_ i: UIImage) -> CGFloat { min(240 / i.size.width, 300 / i.size.height) }
    private var what: String { photo.video ? "video" : "photo" }
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let image {
                Button { large = true } label: { Image(uiImage: image).resizable().frame(width: image.size.width * fit(image), height: image.size.height * fit(image)).clipShape(.rect(cornerRadius: 12))
                    .overlay { if film != nil { Image(systemName: "play.fill").font(.title2).foregroundStyle(Color.paper).frame(width: 56, height: 56).background(Color.raised.opacity(0.85), in: .circle) } } }
                    .buttonStyle(.plain).accessibilityLabel(film == nil ? "Photo" : "Play video")
            } else {
                VStack(spacing: 10) {
                    Image(systemName: photo.video ? (photo.lost || broken ? "video.slash" : "video") : photo.lost || broken ? "photo.badge.exclamationmark" : "photo").font(.title)
                    if broken { Text("This \(what) can't be shown") }
                    else if photo.lost { Text(line.mine ? "This \(what) is gone" : "This \(what) didn't fully arrive") }
                    else if !here { Text(photo.video ? "Video arriving" : "Photo arriving"); ProgressView(value: Double(photo.have), total: Double(photo.of)).frame(width: 130) }
                }
                .font(.subheadline).multilineTextAlignment(.center).frame(width: 200, height: 150)
            }
            if photo.sending > 0 { Text(photo.video ? "Sending. Stay close for about a minute." : "Sending. Stay close for a few seconds.").font(.footnote) }
        }
        .task(id: here) {
            guard here, image == nil else { return }
            guard let d = await model.photo(line.id) else { broken = true; return }
            if photo.video {
                let f = Film(d)
                image = await f.first()
                (film, broken) = (image == nil ? nil : f, image == nil)
                return
            }
            image = await Task.detached {
                CGImageSourceCreateWithData(d as CFData, [kCGImageSourceShouldCache: false] as CFDictionary).flatMap { thumbnail($0, 1200) }.map { UIImage(cgImage: $0) }
            }.value
            broken = image == nil
        }
        .fullScreenCover(isPresented: $large) {
            if let image { Whole(image: image, film: film) { large = false } }
        }
    }
}

/// The whole screen for one photo or video.
struct Whole: View {
    @Environment(Model.self) private var model
    let image: UIImage
    var film: Film?
    let close: () -> Void
    var body: some View {
        Group { if let film { Reel(film: film) } else { Image(uiImage: image).resizable().scaledToFit() } }.frame(maxWidth: .infinity, maxHeight: .infinity).background(Color.ink)
            .overlay(alignment: .topLeading) { if model.highRisk { HoldToWipe().padding(16) } }
            .overlay(alignment: .topTrailing) {
                Button(action: close) { Image(systemName: "xmark").font(.headline).frame(width: 44, height: 44).foregroundStyle(Color.paper).background(Color.raised, in: .circle) }.accessibilityLabel("Close").padding(16)
            }
    }
}
