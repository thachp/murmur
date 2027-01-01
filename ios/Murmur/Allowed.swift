import AVFoundation
import CoreBluetooth
import CoreLocation
import SwiftUI
import UserNotifications

/// What the phone lets Crowdhum do, for the list at the top of Help.
@MainActor @Observable
final class Allowed: NSObject {
    /// `ask`: nobody decided yet. `refused`: only Settings can change it. `off`: allowed, but the phone's own switch is off.
    /// `vague`: only roughly where we are. `unknown`: the phone doesn't tell.
    enum Is { case on, ask, refused, off, vague, unknown }
    enum What: CaseIterable { case bluetooth, network, location, alerts, microphone, camera }
    private(set) var all: [What: Is] = [.network: .unknown]
    @ObservationIgnored private var radio: CBCentralManager?
    @ObservationIgnored private var gps: CLLocationManager?

    func look() {
        switch CBManager.authorization {
        case .allowedAlways:
            if radio == nil { listen() }
            all[.bluetooth] = radio?.state == .poweredOff ? .off : .on
        case .notDetermined: all[.bluetooth] = .ask
        default: all[.bluetooth] = .refused
        }
        if gps == nil { gps = CLLocationManager(); gps?.delegate = self }
        switch gps?.authorizationStatus {
        case .authorizedAlways, .authorizedWhenInUse: all[.location] = gps?.accuracyAuthorization == .reducedAccuracy ? .vague : .on
        case .notDetermined: all[.location] = .ask
        default: all[.location] = .refused
        }
        all[.microphone] = switch AVAudioApplication.shared.recordPermission { case .granted: .on; case .undetermined: .ask; default: .refused }
        all[.camera] = switch AVCaptureDevice.authorizationStatus(for: .video) { case .authorized: .on; case .notDetermined: .ask; default: .refused }
        Task {
            let s = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
            all[.alerts] = s == .notDetermined ? .ask : s == .denied ? .refused : .on
        }
    }
    private func listen() { radio = CBCentralManager(delegate: self, queue: .main, options: [CBCentralManagerOptionShowPowerAlertKey: false]) }
    func ask(_ w: What) {
        switch w {
        // Listening is what makes the phone ask.
        case .bluetooth: listen()
        case .location: gps?.requestWhenInUseAuthorization()
        case .alerts: Task { _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]); look() }
        case .microphone: Task { _ = await AVAudioApplication.requestRecordPermission(); look() }
        case .camera: Task { _ = await AVCaptureDevice.requestAccess(for: .video); look() }
        case .network: break
        }
    }
}
extension Allowed: CBCentralManagerDelegate, CLLocationManagerDelegate {
    nonisolated func centralManagerDidUpdateState(_: CBCentralManager) { Task { @MainActor in look() } }
    nonisolated func locationManagerDidChangeAuthorization(_: CLLocationManager) { Task { @MainActor in look() } }
}

struct Permissions: View {
    @State private var allowed = Allowed()
    @Environment(\.scenePhase) private var phase
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Allowed.What.allCases, id: \.self) { w in
                if w != .bluetooth { Divider() }
                row(w, allowed.all[w])
            }
        }
        .padding(.horizontal, 16).background(Color.panel, in: .rect(cornerRadius: 14))
        .onAppear { allowed.look() }
        // Back from Settings.
        .onChange(of: phase) { _, p in if p == .active { allowed.look() } }
    }
    private func row(_ w: Allowed.What, _ s: Allowed.Is?) -> some View {
        let (icon, name, why) = switch w {
        case .bluetooth: ("antenna.radiowaves.left.and.right", "Bluetooth", "Without it, you can't reach phones around you.")
        case .network: ("wifi", "Local network", "Faster when you share a Wi-Fi.")
        case .location: ("location.fill", "Location", "For the map, warnings near you, and the arrow.")
        case .alerts: ("bell.fill", "Notifications", "Without them, warnings don't show while you're in another app.")
        case .microphone: ("mic.fill", "Microphone", "For voice messages, typing by speaking, and sound in videos.")
        case .camera: ("camera.fill", "Camera", "To scan codes, and take photos and videos.")
        }
        return HStack(spacing: 14) {
            Image(systemName: icon).foregroundStyle(Color.sky).frame(width: 26).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.headline)
                Text(s == .off ? "It's off. Turn it on in Control Center." : s == .vague ? "Precise Location is off, so the arrow can't point the way." : s == .unknown ? "\(why) Your phone doesn't say if it's on." : why)
                    .font(.subheadline).foregroundStyle(s == .off || s == .vague ? Color.amber : .quiet)
            }
            .accessibilityElement(children: .combine)
            Spacer(minLength: 0)
            switch s {
            case .on: Image(systemName: "checkmark.circle.fill").font(.title2).foregroundStyle(Color.mint).accessibilityLabel("On")
            case .ask: Button("Turn on") { allowed.ask(w) }.buttonStyle(Small(fill: .sky, text: .onSky))
            case .refused, .vague: Button("Turn on") { settings() }.buttonStyle(Small(fill: .sky, text: .onSky))
            case .unknown: Button("Check") { settings() }.buttonStyle(Small())
            case .off: Image(systemName: "exclamationmark.circle.fill").font(.title2).foregroundStyle(Color.amber).accessibilityLabel("Off")
            case nil: EmptyView()
            }
        }
        .padding(.vertical, 12)
    }
    private func settings() { if let u = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(u) } }
}
