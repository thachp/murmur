import AVFoundation
import CoreTransferable
import SwiftUI

/// A video played straight from memory, so it never lies around on the phone unencrypted.
final class Film: NSObject, AVAssetResourceLoaderDelegate, @unchecked Sendable {
    let data: Data
    /// The player only keeps a loose hold on us, so whoever plays this has to keep it.
    private(set) var asset: AVURLAsset
    init(_ data: Data) {
        self.data = data
        asset = AVURLAsset(url: URL(string: "memory://film/\(UUID().uuidString).mp4")!)
        super.init()
        asset.resourceLoader.setDelegate(self, queue: DispatchQueue(label: "film"))
    }
    func resourceLoader(_ l: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource r: AVAssetResourceLoadingRequest) -> Bool {
        if let i = r.contentInformationRequest { (i.contentType, i.contentLength, i.isByteRangeAccessSupported) = (AVFileType.mp4.rawValue, Int64(data.count), true) }
        if let d = r.dataRequest {
            let from = Int(d.requestedOffset), to = d.requestsAllDataToEndOfResource ? data.count : min(data.count, from + d.requestedLength)
            guard from <= to else { r.finishLoading(with: URLError(.badServerResponse)); return true }
            d.respond(with: data.subdata(in: from..<to))
        }
        r.finishLoading()
        return true
    }
    /// Its first picture.
    func first() async -> UIImage? {
        let g = AVAssetImageGenerator(asset: asset)
        g.appliesPreferredTrackTransform = true
        g.maximumSize = CGSize(width: 1200, height: 1200)
        return (try? await g.image(at: .zero).image).map { UIImage(cgImage: $0) }
    }
}

/// A video someone chose, copied to where we may read it. Deleted as soon as it's been made small.
struct Picked: Transferable {
    let at: URL
    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { f in
            let to = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).\(f.file.pathExtension)")
            try FileManager.default.copyItem(at: f.file, to: to)
            return Picked(at: to)
        }
    }
}
/// Videos and voice messages left behind if the app was stopped halfway.
func sweepFilms() {
    let all = (try? FileManager.default.contentsOfDirectory(at: .temporaryDirectory, includingPropertiesForKeys: nil)) ?? []
    for f in all where ["mov", "mp4", "m4v", "m4a"].contains(f.pathExtension.lowercased()) { try? FileManager.default.removeItem(at: f) }
}

/// A video on the whole screen: plays once with sound, then again when tapped.
struct Reel: View {
    @Environment(Model.self) private var model
    let film: Film
    @State private var player = AVPlayer()
    @State private var over = false
    var body: some View {
        Screen(player: player)
            .overlay { if over { Image(systemName: "arrow.counterclockwise").font(.title.bold()).foregroundStyle(Color.paper).frame(width: 76, height: 76).background(Color.raised.opacity(0.9), in: .circle) } }
            .contentShape(.rect)
            .onTapGesture(perform: again)
            .accessibilityElement().accessibilityLabel("Video").accessibilityHint("Plays it again").accessibilityAddTraits(.isButton).accessibilityAction(.default, again)
            .onAppear {
                // In high-risk mode the phone's silent switch keeps it quiet.
                try? AVAudioSession.sharedInstance().setCategory(model.highRisk ? .ambient : .playback)
                try? AVAudioSession.sharedInstance().setActive(true)
                // Not to a television nearby.
                player.allowsExternalPlayback = false
                player.replaceCurrentItem(with: AVPlayerItem(asset: film.asset))
                player.play()
            }
            .onDisappear {
                player.pause()
                player.replaceCurrentItem(with: nil)
                try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            }
            .onReceive(NotificationCenter.default.publisher(for: AVPlayerItem.didPlayToEndTimeNotification)) { n in if n.object as? AVPlayerItem === player.currentItem { over = true } }
    }
    private func again() {
        over = false
        player.seek(to: .zero)
        player.play()
    }
}
private struct Screen: UIViewRepresentable {
    let player: AVPlayer
    final class Glass: UIView { override class var layerClass: AnyClass { AVPlayerLayer.self } }
    func makeUIView(context: Context) -> Glass {
        let g = Glass()
        (g.layer as? AVPlayerLayer)?.player = player
        return g
    }
    func updateUIView(_ g: Glass, context: Context) {}
}
