import SwiftUI

/// Who made what's in here, and on what terms. The list is made by licenses/make.py and shared with Android.
struct Licenses: View {
    struct Part: Decodable, Identifiable, Hashable { let names: [String], license: String, on: String, text: String; var id: String { names[0] + license + String(text.count) } }
    private struct All: Decodable { let main: [Part], rest: [Part] }
    @State private var all: All?
    #if DEBUG
    @State private var shown: Part?
    #endif
    var body: some View {
        List {
            if let all {
                Section { ForEach(all.main) { row($0, $0.names[0]) } }.listRowBackground(Color.panel)
                Section("Everything else") { ForEach(all.rest) { p in row(p, p.names.count < 4 ? p.names.joined(separator: ", ") : "\(p.names[0]), \(p.names[1]) and \(p.names.count - 2) more") } }.listRowBackground(Color.panel)
            }
        }
        .scrollContentBackground(.hidden).foregroundStyle(Color.paper).background(Color.ink)
        .navigationTitle("Licenses").navigationBarTitleDisplayMode(.inline)
        #if DEBUG
        .navigationDestination(item: $shown) { Terms(p: $0) }
        #endif
        .task {
            guard all == nil, let u = Bundle.main.url(forResource: "licenses", withExtension: "json") else { return }
            all = await Task.detached { () -> All? in
                guard let d = try? Data(contentsOf: u), let a = try? JSONDecoder().decode(All.self, from: d) else { return nil }
                return All(main: a.main.filter { $0.on.contains("i") }, rest: a.rest.filter { $0.on.contains("i") })
            }.value
            #if DEBUG
            if let n = UserDefaults.standard.string(forKey: "terms").flatMap(Int.init) { shown = all?.main[n] }
            #endif
        }
    }
    private func row(_ p: Part, _ name: String) -> some View {
        NavigationLink { Terms(p: p) } label: { VStack(alignment: .leading, spacing: 2) { Text(name); Text(p.license).font(.subheadline).foregroundStyle(Color.quiet) } }
    }
    private struct Terms: View {
        let p: Part
        var body: some View {
            // In pieces, as some are very long.
            let all = (p.names.count > 1 ? [p.names.joined(separator: ", ")] : []) + p.text.components(separatedBy: "\n\n")
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) { ForEach(all.indices, id: \.self) { i in Text(link(all[i])).font(.footnote).foregroundStyle(i == 0 && p.names.count > 1 ? Color.paper : .quiet).frame(maxWidth: .infinity, alignment: .leading) } }.padding(20)
            }
            .textSelection(.enabled).background(Color.ink).navigationTitle(p.license).navigationBarTitleDisplayMode(.inline)
        }
        private func link(_ t: String) -> AttributedString {
            var s = AttributedString(t)
            guard p.on == "ia" || p.names.count == 1, t.count < 600, let find = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return s }
            for m in find.matches(in: t, range: NSRange(t.startIndex..., in: t)) { if let u = m.url, u.scheme?.hasPrefix("http") == true, let r = Range(m.range, in: t), let a = Range(r, in: s) { s[a].link = u; s[a].foregroundColor = .sky } }
            return s
        }
    }
}
