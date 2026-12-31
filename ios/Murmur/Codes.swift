import AVFoundation
import CoreImage.CIFilterBuiltins
import SwiftUI

struct QR: View {
    let text: String
    var body: some View {
        if let image { Image(uiImage: image).interpolation(.none).resizable().scaledToFit().padding(12).background(.white, in: .rect(cornerRadius: 14)).accessibilityLabel("QR code") }
    }
    private var image: UIImage? {
        let f = CIFilter.qrCodeGenerator()
        f.message = Data(text.utf8)
        f.correctionLevel = "L"
        guard let out = f.outputImage, let cg = CIContext().createCGImage(out, from: out.extent) else { return nil }
        return UIImage(cgImage: cg)
    }
}

/// The camera, looking for QR codes, or why there isn't one.
struct Lens: View {
    let seen: (String) -> Void
    @State private var allowed = AVCaptureDevice.authorizationStatus(for: .video)
    var body: some View {
        Group {
            if AVCaptureDevice.default(for: .video) == nil { Text("No camera here").foregroundStyle(Color.quiet) }
            else if allowed == .authorized { Camera(seen: seen) }
            else if allowed == .notDetermined { ProgressView().task { _ = await AVCaptureDevice.requestAccess(for: .video); allowed = AVCaptureDevice.authorizationStatus(for: .video) } }
            else { Text("Turn on the camera for Crowdhum in Settings.").padding(30) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity).background(Color.panel)
        .overlay { Corners().stroke(Color.sky, style: .init(lineWidth: 5, lineCap: .round, lineJoin: .round)).frame(width: 230, height: 230).accessibilityHidden(true) }
    }
}
private struct Corners: Shape {
    func path(in r: CGRect) -> Path {
        var p = Path()
        let l = r.width * 0.2
        for (x, y, dx, dy) in [(r.minX, r.minY, l, l), (r.maxX, r.minY, -l, l), (r.maxX, r.maxY, -l, -l), (r.minX, r.maxY, l, -l)] {
            p.move(to: .init(x: x, y: y + dy)); p.addLine(to: .init(x: x, y: y)); p.addLine(to: .init(x: x + dx, y: y))
        }
        return p
    }
}

/// Scan an invitation to a crowd.
struct Scanner: View {
    let title: String
    let found: (Scanned) -> Bool
    @Environment(\.dismiss) private var dismiss
    @State private var wrong = false
    var body: some View {
        NavigationStack {
            Lens { if !found(readQr(text: $0)) { wrong = true } }
                .overlay(alignment: .bottom) { if wrong { Text("That's a different kind of code.").padding(14).background(Color.raised, in: .capsule).padding(30) } }
                .navigationTitle(title).navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .foregroundStyle(Color.paper)
    }
}

private struct Camera: UIViewControllerRepresentable {
    let seen: (String) -> Void
    func makeUIViewController(context: Context) -> Eye { let e = Eye(); e.seen = seen; return e }
    func updateUIViewController(_ e: Eye, context: Context) { e.seen = seen }

    final class Eye: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
        var seen: ((String) -> Void)?
        private var last = ""
        private let session = AVCaptureSession()
        private let queue = DispatchQueue(label: "camera")
        private lazy var preview = AVCaptureVideoPreviewLayer(session: session)
        override func viewDidLoad() {
            super.viewDidLoad()
            let out = AVCaptureMetadataOutput()
            guard let cam = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: cam), session.canAddInput(input), session.canAddOutput(out) else { return }
            session.addInput(input)
            session.addOutput(out)
            out.setMetadataObjectsDelegate(self, queue: .main)
            if out.availableMetadataObjectTypes.contains(.qr) { out.metadataObjectTypes = [.qr] }
            preview.videoGravity = .resizeAspectFill
            view.layer.addSublayer(preview)
        }
        override func viewDidLayoutSubviews() { super.viewDidLayoutSubviews(); preview.frame = view.bounds }
        override func viewWillAppear(_ a: Bool) { super.viewWillAppear(a); let s = session; queue.async { s.startRunning() } }
        override func viewWillDisappear(_ a: Bool) { super.viewWillDisappear(a); let s = session; queue.async { s.stopRunning() } }
        func metadataOutput(_ o: AVCaptureMetadataOutput, didOutput all: [AVMetadataObject], from c: AVCaptureConnection) {
            guard let t = (all.first as? AVMetadataMachineReadableCodeObject)?.stringValue, t != last else { return }
            last = t
            seen?(t)
        }
    }
}
