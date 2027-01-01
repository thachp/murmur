import AVFoundation
import CoreImage

/// The first seconds of a video, small enough to go by Bluetooth: a little picture, 15 times a second, with sound.
/// The core then takes everything out that isn't picture or sound.
func squeeze(_ from: URL, most: Int, seconds: Double) async -> Data? {
    let asset = AVURLAsset(url: from)
    guard let video = try? await asset.loadTracks(withMediaType: .video).first, let length = try? await asset.load(.duration), length.seconds > 0.3 else { return nil }
    let sound = try? await asset.loadTracks(withMediaType: .audio).first
    let range = CMTimeRange(start: .zero, duration: min(length, CMTime(seconds: seconds, preferredTimescale: 600)))
    // Busy pictures can come out bigger than asked for, so again with less.
    for (side, rate) in [(320.0, 82_000), (320, 58_000), (256, 38_000), (192, 22_000)] {
        guard !Task.isCancelled else { return nil }
        if let d = await encode(asset, video, sound, range, side, rate), d.count <= most { return d }
    }
    return nil
}

private func encode(_ asset: AVAsset, _ video: AVAssetTrack, _ sound: AVAssetTrack?, _ range: CMTimeRange, _ side: Double, _ rate: Int) async -> Data? {
    guard let (size, turn) = try? await video.load(.naturalSize, .preferredTransform) else { return nil }
    let real = CGRect(origin: .zero, size: size).applying(turn).standardized.size
    guard real.width > 0, real.height > 0 else { return nil }
    let s = min(1, side / max(real.width, real.height))
    // Video is stored in blocks of 16.
    let small = CGSize(width: max(16, (real.width * s / 16).rounded() * 16), height: max(16, (real.height * s / 16).rounded() * 16))
    // Gets each picture the right way up already.
    guard let look = try? await AVMutableVideoComposition.videoComposition(with: asset, applyingCIFiltersWithHandler: { r in
        let i = r.sourceImage, e = i.extent
        r.finish(with: i.transformed(by: .init(translationX: -e.minX, y: -e.minY)).transformed(by: .init(scaleX: small.width / e.width, y: small.height / e.height)).cropped(to: CGRect(origin: .zero, size: small)), context: nil)
    }) else { return nil }
    look.renderSize = small
    look.renderScale = 1
    look.frameDuration = CMTime(value: 1, timescale: 15)
    // Or it keeps the camera's own pace.
    look.sourceTrackIDForFrameTiming = kCMPersistentTrackID_Invalid

    let out = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).mp4")
    defer { try? FileManager.default.removeItem(at: out) }
    guard let reader = try? AVAssetReader(asset: asset), let writer = try? AVAssetWriter(outputURL: out, fileType: .mp4) else { return nil }
    reader.timeRange = range
    let pictures = AVAssetReaderVideoCompositionOutput(videoTracks: [video], videoSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange])
    pictures.videoComposition = look
    guard reader.canAdd(pictures) else { return nil }
    reader.add(pictures)
    let eye = AVAssetWriterInput(mediaType: .video, outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: Int(small.width), AVVideoHeightKey: Int(small.height),
        AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: rate, AVVideoProfileLevelKey: AVVideoProfileLevelH264MainAutoLevel, AVVideoMaxKeyFrameIntervalDurationKey: 5, AVVideoExpectedSourceFrameRateKey: 15] as [String: Any],
    ])
    var lines = [Belt(from: pictures, to: eye)]
    writer.add(eye)
    if let sound {
        let words = AVAssetReaderAudioMixOutput(audioTracks: [sound], audioSettings: [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16_000, AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false])
        let mouth = AVAssetWriterInput(mediaType: .audio, outputSettings: [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 16_000, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 20_000])
        if reader.canAdd(words), writer.canAdd(mouth) { reader.add(words); writer.add(mouth); lines.append(Belt(from: words, to: mouth)) }
    }
    guard reader.startReading(), writer.startWriting() else { return nil }
    writer.startSession(atSourceTime: .zero)
    await withTaskGroup(of: Void.self) { g in for l in lines { g.addTask { await l.run() } } }
    guard reader.status == .completed else { reader.cancelReading(); writer.cancelWriting(); return nil }
    await writer.finishWriting()
    return writer.status == .completed ? try? Data(contentsOf: out) : nil
}

/// Hands on what one side has read whenever the other has room. Only its own queue touches them.
private final class Belt: @unchecked Sendable {
    private let from: AVAssetReaderOutput, to: AVAssetWriterInput
    private let queue = DispatchQueue(label: "squeeze")
    private var done = false
    init(from: AVAssetReaderOutput, to: AVAssetWriterInput) { self.from = from; self.to = to }
    func run() async {
        await withCheckedContinuation { c in
            to.requestMediaDataWhenReady(on: queue) { [self] in
                while !done, to.isReadyForMoreMediaData {
                    if let b = from.copyNextSampleBuffer(), to.append(b) { continue }
                    done = true
                    to.markAsFinished()
                    c.resume()
                }
            }
        }
    }
}
