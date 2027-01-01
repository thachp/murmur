import AVFoundation
import ImageIO
import PhotosUI
import SwiftUI

/// A photo about to be sent, already as small as it will travel.
struct Shot: Equatable { let jpeg: Data, image: UIImage }

/// Drawn anew at a small size, so nothing else in the file comes along. The core strips it again.
func shrink(_ file: Data) -> Shot? {
    guard let from = CGImageSourceCreateWithData(file as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
    let most = Int(maxPhoto())
    for (side, quality) in [(960, 0.5), (800, 0.45), (800, 0.3), (640, 0.4), (640, 0.25), (480, 0.3), (360, 0.3), (240, 0.2)] {
        guard let small = thumbnail(from, side) else { return nil }
        let f = UIGraphicsImageRendererFormat()
        (f.scale, f.opaque, f.preferredRange) = (1, true, .standard)
        let size = CGSize(width: small.width, height: small.height)
        let image = UIGraphicsImageRenderer(size: size, format: f).image { _ in UIImage(cgImage: small).draw(in: CGRect(origin: .zero, size: size)) }
        if let d = image.jpegData(compressionQuality: quality), d.count <= most { return Shot(jpeg: d, image: image) }
    }
    return nil
}
private func thumbnail(_ from: CGImageSource, _ side: Int) -> CGImage? {
    CGImageSourceCreateThumbnailAtIndex(from, 0, [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: side] as CFDictionary)
}

/// The button in the text box.
struct Attach: View {
    @Environment(Model.self) private var model
    /// Written out, where it isn't in a text box.
    var name: String?
    let took: (Shot) -> Void
    @State private var choosing = false
    @State private var snapping = false
    @State private var item: PhotosPickerItem?
    @State private var busy = false
    var body: some View {
        Menu {
            if UIImagePickerController.isSourceTypeAvailable(.camera) { Button("Take a photo", systemImage: "camera", action: snap) }
            Button("Choose a photo", systemImage: "photo.on.rectangle") { choosing = true }
        } label: {
            if let name { Label(busy ? "One moment..." : name, systemImage: "camera.fill").font(.subheadline.weight(.semibold)).padding(.horizontal, 16).frame(maxWidth: .infinity, minHeight: 48).foregroundStyle(Color.paper).background(Color.raised, in: .rect(cornerRadius: 12)) }
            else { Group { if busy { ProgressView() } else { Image(systemName: "photo").font(.title3) } }.frame(width: 40, height: 48).foregroundStyle(Color.quiet).contentShape(.rect) }
        }
        .disabled(busy).accessibilityLabel(name ?? "Send a photo")
        .photosPicker(isPresented: $choosing, selection: $item, matching: .images)
        .onChange(of: item) { _, i in
            guard let i else { return }
            item = nil
            Task { await use { try? await i.loadTransferable(type: Data.self) } }
        }
        .fullScreenCover(isPresented: $snapping) {
            Shutter { image in
                snapping = false
                if let image { Task { await use { image.jpegData(compressionQuality: 0.9) } } }
            }
            .ignoresSafeArea()
        }
    }
    private func snap() {
        Task {
            if await AVCaptureDevice.requestAccess(for: .video) { snapping = true } else { model.say("Turn on the camera for Crowdhum in Settings.") }
        }
    }
    private func use(_ load: @escaping () async -> Data?) async {
        busy = true
        defer { busy = false }
        guard let d = await load(), let s = await Task.detached(operation: { shrink(d) }).value else { return model.say("That photo can't be used. Try another.") }
        took(s)
    }
}

/// The system's camera. What it takes isn't saved on the phone.
private struct Shutter: UIViewControllerRepresentable {
    let done: (UIImage?) -> Void
    func makeUIViewController(context: Context) -> UIImagePickerController {
        let c = UIImagePickerController()
        c.sourceType = .camera
        c.delegate = context.coordinator
        return c
    }
    func updateUIViewController(_ c: UIImagePickerController, context: Context) {}
    func makeCoordinator() -> Hand { Hand(done: done) }
    final class Hand: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (UIImage?) -> Void
        init(done: @escaping (UIImage?) -> Void) { self.done = done }
        func imagePickerController(_ c: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) { done(info[.originalImage] as? UIImage) }
        func imagePickerControllerDidCancel(_ c: UIImagePickerController) { done(nil) }
    }
}

/// A photo in the chat, or how much of it is here.
struct Picture: View {
    @Environment(Model.self) private var model
    let line: Line, photo: Photo
    @State private var image: UIImage?
    @State private var broken = false
    @State private var large = false
    private var here: Bool { photo.have == photo.of }
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let image {
                Button { large = true } label: { Image(uiImage: image).resizable().scaledToFit().frame(maxWidth: 240, maxHeight: 300).clipShape(.rect(cornerRadius: 12)) }
                    .buttonStyle(.plain).accessibilityLabel("Photo")
            } else {
                VStack(spacing: 10) {
                    Image(systemName: photo.lost || broken ? "photo.badge.exclamationmark" : "photo").font(.title)
                    if broken { Text("This photo can't be shown") }
                    else if photo.lost { Text(line.mine ? "This photo is gone" : "This photo didn't fully arrive") }
                    else if !here { Text("Photo arriving"); ProgressView(value: Double(photo.have), total: Double(photo.of)).frame(width: 130) }
                }
                .font(.subheadline).multilineTextAlignment(.center).frame(width: 200, height: 150)
            }
            if photo.sending > 0 { Text("Sending. Stay close for a few seconds.").font(.footnote) }
        }
        .task(id: here) {
            guard here, image == nil else { return }
            guard let d = await model.photo(line.id) else { broken = true; return }
            image = await Task.detached {
                CGImageSourceCreateWithData(d as CFData, [kCGImageSourceShouldCache: false] as CFDictionary).flatMap { thumbnail($0, 1200) }.map { UIImage(cgImage: $0) }
            }.value
            broken = image == nil
        }
        .fullScreenCover(isPresented: $large) {
            if let image { Whole(image: image) { large = false } }
        }
    }
}

/// The whole screen for one photo.
struct Whole: View {
    @Environment(Model.self) private var model
    let image: UIImage, close: () -> Void
    var body: some View {
        Image(uiImage: image).resizable().scaledToFit().frame(maxWidth: .infinity, maxHeight: .infinity).background(Color.ink)
            .overlay(alignment: .topLeading) { if model.highRisk { HoldToWipe().padding(16) } }
            .overlay(alignment: .topTrailing) {
                Button(action: close) { Image(systemName: "xmark").font(.headline).frame(width: 44, height: 44).foregroundStyle(Color.paper).background(Color.raised, in: .circle) }.accessibilityLabel("Close").padding(16)
            }
    }
}
