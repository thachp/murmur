import CoreLocation
import MapLibre
import Network
import SwiftUI

/// One saved piece of the street map, in its own file.
struct Area: Identifiable, Equatable {
    let file: URL, bounds: Bounds, bytes: Int, saved: Date
    var id: String { file.lastPathComponent }
}

/// The street maps kept on this phone: a few files, each cut out of a map of the world.
@MainActor @Observable
final class Streets {
    /// Oldest first.
    private(set) var areas: [Area] = []
    static let most = 5
    var full: Bool { areas.count >= Self.most }
    /// The map whose edge offer was turned down, until the app closes.
    var notNow: String?
    /// From 0 to 1 while saving.
    private(set) var progress: Double?
    private(set) var megabytes = 0
    /// The map on screen. Not watched: it's only here so the choice is steady.
    @ObservationIgnored private var showing: String?
    @ObservationIgnored private var job: Task<Void, Never>?
    /// The one being saved wasn't asked for.
    @ObservationIgnored private var unasked = false
    /// Someone stopped or deleted a map, so don't get it right back. Until the app closes.
    private var paused = false
    /// Whether to try again without being asked.
    var trying: Bool { !paused }
    func again() { (paused, nextTry) = (false, .distantPast) }
    @ObservationIgnored private var nextTry = Date.distantPast
    private static let net = { let m = NWPathMonitor(); m.start(queue: .global(qos: .utility)); return m }()

    /// No spaces in these paths; the map library can't read them. Versions with a single map called it "streets.pmtiles".
    private static var new: URL { URL.libraryDirectory.appending(path: "streets-\(UUID().uuidString).pmtiles") }
    private static let coming = URL.libraryDirectory.appending(path: "streets.part")
    // Free daily maps by the Protomaps project. Fine for a prototype; a real release needs its own copy.
    private static let server = "https://build.protomaps.com/"

    init() { look() }

    private func look() {
        let all = (try? FileManager.default.contentsOfDirectory(at: .libraryDirectory, includingPropertiesForKeys: nil)) ?? []
        areas = all.filter { $0.lastPathComponent.hasPrefix("streets") && $0.pathExtension == "pmtiles" }.compactMap { f in
            guard let b = mapBounds(path: f.path) else { return nil }
            let about = try? FileManager.default.attributesOfItem(atPath: f.path)
            // Not the address we were given, which can be written another way.
            return Area(file: URL.libraryDirectory.appending(path: f.lastPathComponent), bounds: b, bytes: about?[.size] as? Int ?? 0, saved: about?[.modificationDate] as? Date ?? .distantPast)
        }.sorted { $0.saved < $1.saved }
    }
    /// The map to show here, and whether its edge is near.
    func here(_ c: CLLocationCoordinate2D) -> (area: Area, nearEdge: Bool)? {
        let now = areas.firstIndex { $0.id == showing }.map(UInt32.init)
        guard let p = pickMap(maps: areas.map(\.bounds), showing: now, lat: c.latitude, lon: c.longitude) else { return nil }
        let a = areas[Int(p.index)]
        showing = a.id
        return (a, p.nearEdge)
    }
    /// Saves the map here if there's none, or the next one near the edge. Quiet if it can't.
    func auto(_ c: CLLocationCoordinate2D?, _ model: Model) {
        guard model.savesMaps else { if unasked { job?.cancel() }; return }
        let net = Self.net.currentPath
        guard let c, !paused, !full, job == nil, .now > nextTry, UIApplication.shared.applicationState == .active, net.status == .satisfied, !net.isConstrained else { return }
        if let on = here(c), !on.nearEdge || notNow == on.area.id { return }
        save(around: c, unasked: true, model)
    }
    /// Get a newer copy of a map we have.
    func update(_ a: Area, _ model: Model) {
        save(around: .init(latitude: (a.bounds.south + a.bounds.north) / 2, longitude: (a.bounds.west + a.bounds.east) / 2), instead: a, model)
    }
    func save(around c: CLLocationCoordinate2D, instead old: Area? = nil, unasked: Bool = false, _ model: Model) {
        guard job == nil else { return }
        guard old != nil || !full else { model.say(Self.tooMany); return }
        progress = 0
        megabytes = 0
        self.unasked = unasked
        job = Task {
            do {
                let cutter = MapCutter(lat: c.latitude, lon: c.longitude, path: Self.coming.path)
                try await fetch(cutter)
                try keep(Self.coming, instead: old)
                model.say("Map saved. It works without internet.")
            } catch is CancellationError {} catch {
                // Stopping it ends up here too.
                if Task.isCancelled {} else if unasked { nextTry = .now + 600 } else { if error is Oops { model.tell(error) } else { model.say("The map couldn't be downloaded. Check your internet and try again.") } }
            }
            try? FileManager.default.removeItem(at: Self.coming)
            progress = nil
            job = nil
            self.unasked = false
        }
    }
    func stop() { paused = true; job?.cancel() }
    private static let tooMany = "You have \(most) maps, the most Crowdhum keeps. Delete one first."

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
        // Both would write to the same place.
        guard job == nil else { model.say("Wait until the map is saved."); return }
        let allowed = given.startAccessingSecurityScopedResource()
        defer { if allowed { given.stopAccessingSecurityScopedResource() } }
        do {
            try? FileManager.default.removeItem(at: Self.coming)
            try FileManager.default.copyItem(at: given, to: Self.coming)
            defer { try? FileManager.default.removeItem(at: Self.coming) }
            guard let b = mapBounds(path: Self.coming.path) else { model.say("That isn't a street map."); return }
            guard !full || areas.contains(where: { $0.bounds == b }) else { model.say(Self.tooMany); return }
            try keep(Self.coming)
            model.say("The map is ready.")
        } catch { model.say("That file couldn't be read.") }
    }
    /// Takes the place of `old`, and of any map of exactly the same area.
    private func keep(_ part: URL, instead old: Area? = nil) throws {
        guard let b = mapBounds(path: part.path) else { throw NoMap() }
        // A new name each time, so the map on screen never mixes two files.
        var f = Self.new, v = URLResourceValues()
        try FileManager.default.moveItem(at: part, to: f)
        // Not in iCloud, and unreadable while the phone is locked.
        v.isExcludedFromBackup = true
        try? f.setResourceValues(v)
        try? FileManager.default.setAttributes([.protectionKey: FileProtectionType.completeUnlessOpen, .modificationDate: Date.now], ofItemAtPath: f.path)
        for a in areas where a.id == old?.id || a.bounds == b { try? FileManager.default.removeItem(at: a.file) }
        look()
    }
    func delete(_ a: Area) { paused = true; try? FileManager.default.removeItem(at: a.file); look() }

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
    let area: Area
    let here: CLLocationCoordinate2D
    let marks: [Spot: Alert]
    /// The marked square.
    var picked: Spot?
    /// Where we parked.
    var car: Place?
    /// What people point out, and photos that are here.
    var pins: [Spot: [Pin]] = [:]
    var shots: [String: UIImage] = [:]
    /// Changing it brings the map back to where you are.
    let center: Int
    var showing = false
    /// Whether a warning is new here, so worth a pulse. True only once.
    var fresh: (Alert) -> Bool = { _ in false }
    /// Without it, this map only shows the marked square, closer in.
    var hold: ((Spot) -> Void)?
    let tap: (Spot) -> Void

    func makeCoordinator() -> Drawer { Drawer(self) }
    func makeUIView(context: Context) -> MLNMapView {
        let m = MLNMapView(frame: .zero, styleURL: style())
        m.delegate = context.coordinator
        m.logoView.isHidden = true
        m.attributionButton.isHidden = true
        m.allowsTilting = false
        // All over the screen, the title and the menu are on top.
        if hold != nil { m.compassViewPosition = .topLeft; m.compassViewMargins = .init(x: 12, y: 76) }
        m.minimumZoomLevel = 10
        m.maximumZoomLevel = 18
        m.tintColor = UIColor(Color.sky)
        // While choosing, closer in and on the chosen square.
        m.setCenter(hold == nil ? picked.map(context.coordinator.middle) ?? here : here, zoomLevel: hold == nil ? 15.2 : 14.6, animated: false)
        let t = UITapGestureRecognizer(target: context.coordinator, action: #selector(Drawer.tapped))
        for g in m.gestureRecognizers ?? [] { if let g = g as? UITapGestureRecognizer, g.numberOfTapsRequired > 1 { t.require(toFail: g) } }
        m.addGestureRecognizer(t)
        if hold != nil {
            let h = UILongPressGestureRecognizer(target: context.coordinator, action: #selector(Drawer.held))
            h.minimumPressDuration = 0.4
            m.addGestureRecognizer(h)
        }
        return m
    }
    func updateUIView(_ m: MLNMapView, context: Context) {
        let was = context.coordinator.map
        context.coordinator.map = self
        if was.center != center { m.setCenter(here, zoomLevel: 14.6, animated: true) }
        context.coordinator.draw(m)
    }

    /// The style in the app, pointed at the files on this phone.
    private func style() -> URL? {
        guard let u = Bundle.main.url(forResource: "streets", withExtension: "json"), var s = try? String(contentsOf: u, encoding: .utf8) else { return nil }
        s = s.replacingOccurrences(of: "\"GLYPHS\"", with: "\"\(Bundle.main.bundleURL.absoluteString)noto-{range}.pbf\"")
            .replacingOccurrences(of: "\"STREETS\"", with: "\"pmtiles://\(area.file.absoluteString)\"")
        let out = URL.temporaryDirectory.appending(path: area.id + ".json")
        try? s.write(to: out, atomically: true, encoding: .utf8)
        return out
    }

    @MainActor final class Drawer: NSObject, @preconcurrency MLNMapViewDelegate {
        var map: StreetMap
        private var squares: MLNShapeSource?, chosen: MLNShapeSource?, you: MLNShapeSource?, grid: MLNShapeSource?, car: MLNShapeSource?, pins: MLNShapeSource?
        private var drawn: Set<String> = []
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
            let g = MLNShapeSource(identifier: "grid", shape: nil), q = MLNShapeSource(identifier: "squares", shape: nil), y = MLNShapeSource(identifier: "you", shape: nil), k = MLNShapeSource(identifier: "chosen", shape: nil), p = MLNShapeSource(identifier: "car", shape: nil), n = MLNShapeSource(identifier: "pins", shape: nil)
            for s in [g, q, y, k, p, n] { style.addSource(s) }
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
            let spot = MLNCircleStyleLayer(identifier: "car", source: p), word = MLNSymbolStyleLayer(identifier: "car-name", source: p)
            spot.circleRadius = NSExpression(forConstantValue: 17)
            spot.circleColor = NSExpression(forConstantValue: UIColor(Color.paper))
            spot.circleStrokeColor = NSExpression(forConstantValue: UIColor(Color.ink))
            spot.circleStrokeWidth = NSExpression(forConstantValue: 3)
            word.text = NSExpression(forConstantValue: "Car")
            word.textFontNames = NSExpression(forConstantValue: ["noto"])
            word.textFontSize = NSExpression(forConstantValue: 12)
            word.textColor = NSExpression(forConstantValue: UIColor(Color.ink))
            word.textAllowsOverlap = NSExpression(forConstantValue: true)
            // Under the warnings, which matter more.
            let nice = MLNSymbolStyleLayer(identifier: "pins", source: n)
            nice.iconImageName = NSExpression(forKeyPath: "icon")
            nice.iconAllowsOverlap = NSExpression(forConstantValue: true)
            nice.iconIgnoresPlacement = NSExpression(forConstantValue: true)
            for l in [lines, tint, frame, nice, sure, safe, maybe, edge, names("sure-name", "sure == 1", .onAmber), names("maybe-name", "sure == 0", .paper), spot, word, ring, dot] as [MLNStyleLayer] { style.addLayer(l) }
            (grid, squares, you, chosen, car, pins) = (g, q, y, k, p, n)
            drawn = []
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
            car?.shape = map.car.map { let f = MLNPointFeature(); f.coordinate = .init(latitude: $0.lat, longitude: $0.lon); return f }
            pins?.shape = MLNShapeCollectionFeature(shapes: map.pins.compactMap { spot, all in
                // People we've met first.
                guard let p = all.first(where: \.met) ?? all.first, let style = m.style else { return nil }
                let photo = map.shots[p.id], icon = "pin-\(p.id)-\(photo != nil)-\(all.count)"
                if drawn.insert(icon).inserted { style.setImage(pinImage(photo, color: p.color, name: p.met ? (p.mine ? "You" : p.from) : "", more: all.count - 1), forName: icon) }
                let f = MLNPointFeature(), c = middle(spot)
                // Beside a warning rather than behind it.
                f.coordinate = map.marks[spot] == nil ? c : .init(latitude: c.latitude + 0.0008, longitude: c.longitude)
                f.attributes = ["icon": icon]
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
        @objc func tapped(_ g: UITapGestureRecognizer) { if let s = spot(g) { map.tap(s) } }
        @objc func held(_ g: UILongPressGestureRecognizer) { if g.state == .began, let s = spot(g) { map.hold?(s) } }
        private func spot(_ g: UIGestureRecognizer) -> Spot? {
            guard let m = g.view as? MLNMapView else { return nil }
            let c = m.convert(g.location(in: m), toCoordinateFrom: m)
            return Spot(east: Self.cell(c.longitude) - Self.cell(map.here.longitude), north: Self.cell(c.latitude) - Self.cell(map.here.latitude))
        }
    }
}
