import CoreLocation
import MapLibre
import SwiftUI

/// The street map kept on this phone: one file, cut out of a map of the world.
@MainActor @Observable
final class Streets {
    private(set) var covers: Bounds?
    /// From 0 to 1 while saving.
    private(set) var progress: Double?
    private(set) var megabytes = 0
    /// Goes up when the file changes, so the map is drawn anew.
    private(set) var version = 0
    @ObservationIgnored private var job: Task<Void, Never>?

    /// No spaces in this path; the map library can't read them.
    static let file = URL.libraryDirectory.appending(path: "streets.pmtiles")
    private static let coming = URL.libraryDirectory.appending(path: "streets.part")
    // Free daily maps by the Protomaps project. Fine for a prototype; a real release needs its own copy.
    private static let server = "https://build.protomaps.com/"

    init() { covers = mapBounds(path: Self.file.path) }

    func has(_ c: CLLocationCoordinate2D) -> Bool {
        guard let b = covers else { return false }
        return (b.south...b.north).contains(c.latitude) && (b.west...b.east).contains(c.longitude)
    }
    func save(around c: CLLocationCoordinate2D, _ model: Model) {
        guard job == nil else { return }
        progress = 0
        megabytes = 0
        job = Task {
            do {
                let cutter = MapCutter(lat: c.latitude, lon: c.longitude, path: Self.coming.path)
                try await fetch(cutter)
                try keep(Self.coming)
                model.say("The street map is saved. It works without internet from now on.")
            } catch is CancellationError {} catch {
                if !Task.isCancelled { if error is Oops { model.tell(error) } else { model.say("The map couldn't be downloaded. Check your internet and try again.") } }
            }
            try? FileManager.default.removeItem(at: Self.coming)
            progress = nil
            job = nil
        }
    }
    func stop() { job?.cancel() }

    private struct NoMap: Error {}
    private func fetch(_ cutter: MapCutter) async throws {
        // Leaves no cookies or copies behind.
        let web = URLSession(configuration: .ephemeral)
        defer { web.invalidateAndCancel() }
        var source: URL?
        while let part = cutter.next() {
            try Task.checkCancellation()
            var data: Data?
            if let source { data = try await get(web, source, part) } else {
                // There's a new map most days; look for the latest.
                for day in 0..<9 {
                    guard let u = URL(string: Self.server + Self.name(day)) else { continue }
                    if let d = try await get(web, u, part) { data = d; source = u; break }
                }
            }
            guard let data else { throw NoMap() }
            try await Task.detached { try cutter.give(bytes: data) }.value
            progress = cutter.progress()
            megabytes = Int(cutter.size() / 1_000_000)
        }
    }
    private func get(_ web: URLSession, _ url: URL, _ p: Part) async throws -> Data? {
        var r = URLRequest(url: url, timeoutInterval: 60)
        r.setValue("bytes=\(p.from)-\(p.from + p.length - 1)", forHTTPHeaderField: "Range")
        // Otherwise it would name this app.
        r.setValue("pmtiles", forHTTPHeaderField: "User-Agent")
        let (data, answer) = try await web.data(for: r)
        return (answer as? HTTPURLResponse)?.statusCode == 206 ? data : nil
    }
    private static func name(_ daysAgo: Int) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.calendar = Calendar(identifier: .gregorian)
        f.timeZone = TimeZone(identifier: "UTC")
        f.dateFormat = "yyyyMMdd"
        return f.string(from: .now.addingTimeInterval(-86400 * Double(daysAgo))) + ".pmtiles"
    }

    /// Use a map file someone gave us.
    func open(_ given: URL, _ model: Model) {
        let allowed = given.startAccessingSecurityScopedResource()
        defer { if allowed { given.stopAccessingSecurityScopedResource() } }
        do {
            try? FileManager.default.removeItem(at: Self.coming)
            try FileManager.default.copyItem(at: given, to: Self.coming)
            guard mapBounds(path: Self.coming.path) != nil else { model.say("That isn't a street map."); try? FileManager.default.removeItem(at: Self.coming); return }
            try keep(Self.coming)
            model.say("The map is ready.")
        } catch { model.say("That file couldn't be read.") }
    }
    private func keep(_ new: URL) throws {
        try? FileManager.default.removeItem(at: Self.file)
        try FileManager.default.moveItem(at: new, to: Self.file)
        var f = Self.file, v = URLResourceValues()
        // Not in iCloud, and unreadable while the phone is locked.
        v.isExcludedFromBackup = true
        try? f.setResourceValues(v)
        try? FileManager.default.setAttributes([.protectionKey: FileProtectionType.completeUnlessOpen], ofItemAtPath: f.path)
        covers = mapBounds(path: f.path)
        version += 1
    }
    func delete() { try? FileManager.default.removeItem(at: Self.file); covers = nil; version += 1 }

    /// Everything this app ever put on disk. Only when closing for good.
    nonisolated static func eraseDisk() {
        // First, as it's instant and makes the rest unreadable.
        Safe.destroy()
        let fm = FileManager.default
        for place in [URL.libraryDirectory, URL.temporaryDirectory, URL.documentsDirectory] {
            for f in (try? fm.contentsOfDirectory(at: place, includingPropertiesForKeys: nil)) ?? [] {
                // The system's own folders can't go, but what's in them can.
                if (try? fm.removeItem(at: f)) == nil { for g in (try? fm.contentsOfDirectory(at: f, includingPropertiesForKeys: nil)) ?? [] { try? fm.removeItem(at: g) } }
            }
        }
    }
}

/// Streets with the warning squares on top.
struct StreetMap: UIViewRepresentable {
    let here: CLLocationCoordinate2D
    let marks: [Spot: Alert]
    /// The square being warned about, if choosing one.
    var picked: Spot?
    /// Changing it brings the map back to where you are.
    let center: Int
    var showing = false
    /// Whether a warning is new here, so worth a pulse. True only once.
    var fresh: (Alert) -> Bool = { _ in false }
    let tap: (Spot) -> Void

    func makeCoordinator() -> Drawer { Drawer(self) }
    func makeUIView(context: Context) -> MLNMapView {
        let m = MLNMapView(frame: .zero, styleURL: Self.style())
        m.delegate = context.coordinator
        m.logoView.isHidden = true
        m.attributionButton.isHidden = true
        m.allowsTilting = false
        m.minimumZoomLevel = 10
        m.maximumZoomLevel = 18
        m.tintColor = UIColor(Color.sky)
        // While choosing, closer in and on the chosen square.
        m.setCenter(picked.map(context.coordinator.middle) ?? here, zoomLevel: picked == nil ? 14.6 : 15.2, animated: false)
        let t = UITapGestureRecognizer(target: context.coordinator, action: #selector(Drawer.tapped))
        for g in m.gestureRecognizers ?? [] { if let g = g as? UITapGestureRecognizer, g.numberOfTapsRequired > 1 { t.require(toFail: g) } }
        m.addGestureRecognizer(t)
        return m
    }
    func updateUIView(_ m: MLNMapView, context: Context) {
        let was = context.coordinator.map
        context.coordinator.map = self
        if was.center != center { m.setCenter(here, zoomLevel: 14.6, animated: true) }
        context.coordinator.draw(m)
    }

    /// The style in the app, pointed at the files on this phone.
    private static func style() -> URL? {
        guard let u = Bundle.main.url(forResource: "streets", withExtension: "json"), var s = try? String(contentsOf: u, encoding: .utf8) else { return nil }
        s = s.replacingOccurrences(of: "\"GLYPHS\"", with: "\"\(Bundle.main.bundleURL.absoluteString)noto-{range}.pbf\"")
            .replacingOccurrences(of: "\"STREETS\"", with: "\"pmtiles://\(Streets.file.absoluteString)\"")
        let out = URL.temporaryDirectory.appending(path: "streets-style.json")
        try? s.write(to: out, atomically: true, encoding: .utf8)
        return out
    }

    @MainActor final class Drawer: NSObject, @preconcurrency MLNMapViewDelegate {
        var map: StreetMap
        private var squares: MLNShapeSource?, chosen: MLNShapeSource?, you: MLNShapeSource?, grid: MLNShapeSource?
        init(_ m: StreetMap) { map = m }

        private static func cell(_ v: Double) -> Int { Int((v * 1000).rounded(.down)) }
        private func corner(_ s: Spot) -> CLLocationCoordinate2D {
            .init(latitude: Double(Self.cell(map.here.latitude) + s.north) / 1000, longitude: Double(Self.cell(map.here.longitude) + s.east) / 1000)
        }
        func middle(_ s: Spot) -> CLLocationCoordinate2D {
            let c = corner(s)
            return .init(latitude: c.latitude + 0.0005, longitude: c.longitude + 0.0005)
        }
        private func outline(_ s: Spot) -> [CLLocationCoordinate2D] {
            [s, Spot(east: s.east + 1, north: s.north), Spot(east: s.east + 1, north: s.north + 1), Spot(east: s.east, north: s.north + 1), s].map(corner)
        }
        func mapView(_ m: MLNMapView, didFinishLoading style: MLNStyle) {
            let g = MLNShapeSource(identifier: "grid", shape: nil), q = MLNShapeSource(identifier: "squares", shape: nil), y = MLNShapeSource(identifier: "you", shape: nil), k = MLNShapeSource(identifier: "chosen", shape: nil)
            for s in [g, q, y, k] { style.addSource(s) }
            let lines = MLNLineStyleLayer(identifier: "grid", source: g)
            lines.lineColor = NSExpression(forConstantValue: UIColor(Color.quiet))
            lines.lineOpacity = NSExpression(forConstantValue: 0.22)
            lines.minimumZoomLevel = 13.5
            let sure = MLNFillStyleLayer(identifier: "sure", source: q)
            sure.predicate = NSPredicate(format: "sure == 1")
            sure.fillColor = NSExpression(forConstantValue: UIColor(Color.amber))
            sure.fillOpacity = NSExpression(forConstantValue: 0.88)
            let safe = MLNFillStyleLayer(identifier: "safe", source: q)
            safe.predicate = NSPredicate(format: "sure == 1 AND safe == 1")
            safe.fillColor = NSExpression(forConstantValue: UIColor(Color.mint))
            let maybe = MLNFillStyleLayer(identifier: "maybe", source: q)
            maybe.predicate = NSPredicate(format: "sure == 0")
            maybe.fillColor = NSExpression(forConstantValue: UIColor(Color.ink))
            maybe.fillOpacity = NSExpression(forConstantValue: 0.7)
            let edge = MLNLineStyleLayer(identifier: "maybe-edge", source: q)
            edge.predicate = NSPredicate(format: "sure == 0")
            edge.lineColor = NSExpression(forConstantValue: UIColor(Color.paper))
            edge.lineWidth = NSExpression(forConstantValue: 2)
            edge.lineDashPattern = NSExpression(forConstantValue: [3, 2])
            func names(_ id: String, _ when: String, _ color: Color) -> MLNSymbolStyleLayer {
                let l = MLNSymbolStyleLayer(identifier: id, source: q)
                l.predicate = NSPredicate(format: when)
                l.text = NSExpression(forKeyPath: "name")
                l.textFontNames = NSExpression(forConstantValue: ["noto"])
                l.textFontSize = NSExpression(forConstantValue: 13)
                l.textColor = NSExpression(forConstantValue: UIColor(color))
                l.textAllowsOverlap = NSExpression(forConstantValue: true)
                return l
            }
            let ring = MLNCircleStyleLayer(identifier: "ring", source: y), dot = MLNCircleStyleLayer(identifier: "dot", source: y)
            ring.circleRadius = NSExpression(forConstantValue: 18)
            ring.circleColor = NSExpression(forConstantValue: UIColor(Color.sky))
            ring.circleOpacity = NSExpression(forConstantValue: 0.25)
            dot.circleRadius = NSExpression(forConstantValue: 8)
            dot.circleColor = NSExpression(forConstantValue: UIColor(Color.sky))
            dot.circleStrokeColor = NSExpression(forConstantValue: UIColor(Color.ink))
            dot.circleStrokeWidth = NSExpression(forConstantValue: 3)
            // A tint, so the streets under it stay readable.
            let tint = MLNFillStyleLayer(identifier: "chosen", source: k), frame = MLNLineStyleLayer(identifier: "chosen-edge", source: k)
            tint.fillColor = NSExpression(forConstantValue: UIColor(Color.amber))
            tint.fillOpacity = NSExpression(forConstantValue: 0.3)
            frame.lineColor = NSExpression(forConstantValue: UIColor(Color.amber))
            frame.lineWidth = NSExpression(forConstantValue: 3)
            for l in [lines, tint, frame, sure, safe, maybe, edge, names("sure-name", "sure == 1", .onAmber), names("maybe-name", "sure == 0", .paper), ring, dot] as [MLNStyleLayer] { style.addLayer(l) }
            (grid, squares, you, chosen) = (g, q, y, k)
            draw(m)
        }
        func draw(_ m: MLNMapView) {
            guard let squares, let you, let grid, let chosen else { return }
            chosen.shape = map.picked.map { let c = outline($0); return MLNPolygonFeature(coordinates: c, count: UInt(c.count)) }
            squares.shape = MLNShapeCollectionFeature(shapes: map.marks.map { spot, a in
                let c = outline(spot)
                let f = MLNPolygonFeature(coordinates: c, count: UInt(c.count))
                f.attributes = ["sure": a.sure ? 1 : 0, "safe": a.danger == .safe ? 1 : 0, "name": (a.danger?.short ?? "Go") + (a.sure ? "" : "?")]
                return f
            })
            let p = MLNPointFeature()
            p.coordinate = map.here
            you.shape = p
            if map.showing { for (spot, a) in map.marks where map.fresh(a) { pulse(m, spot, a) } }
            let r = 12
            grid.shape = MLNShapeCollectionFeature(shapes: (-r...r + 1).flatMap { i in
                [[Spot(east: i, north: -r), Spot(east: i, north: r + 1)], [Spot(east: -r, north: i), Spot(east: r + 1, north: i)]].map { l in let c = l.map(corner); return MLNPolylineFeature(coordinates: c, count: 2) }
            })
        }
        private func pulse(_ m: MLNMapView, _ s: Spot, _ a: Alert) {
            guard !UIAccessibility.isReduceMotionEnabled else { return }
            let v = UIView(frame: CGRect(x: 0, y: 0, width: 40, height: 40))
            v.center = m.convert(middle(s), toPointTo: m)
            v.isUserInteractionEnabled = false
            v.layer.cornerRadius = 10
            v.layer.borderWidth = 4
            v.layer.borderColor = UIColor(a.danger == .safe ? Color.mint : .amber).cgColor
            m.addSubview(v)
            UIView.animate(withDuration: 1, delay: 0, options: [.curveEaseOut, .allowUserInteraction]) {
                UIView.modifyAnimations(withRepeatCount: 3, autoreverses: false) { v.transform = .init(scaleX: 2.8, y: 2.8); v.alpha = 0 }
            } completion: { _ in v.removeFromSuperview() }
        }
        @objc func tapped(_ g: UITapGestureRecognizer) {
            guard let m = g.view as? MLNMapView else { return }
            let c = m.convert(g.location(in: m), toCoordinateFrom: m)
            map.tap(Spot(east: Self.cell(c.longitude) - Self.cell(map.here.longitude), north: Self.cell(c.latitude) - Self.cell(map.here.latitude)))
        }
    }
}
