import GbaKit
import SwiftUI

/// Everything inside: the picture and what changes on its way down, the
/// sound, and what's being copied.
struct ChipsWindow: View {
    enum Tab: String, CaseIterable, Identifiable { case raster = "Raster", sound = "Sound", copying = "DMA and Timers", everything = "The Rest"; var id: Self { self } }
    @State private var machine = Machine.shared
    @State private var tab: Tab
    init(tab: Tab = .raster) { _tab = State(initialValue: tab) }
    private var d: DebuggerModel { machine.debugger }

    var body: some View {
        let _ = d.hardwareNumber
        Group {
            switch tab {
            case .raster: RasterView(h: d.hardware)
            case .sound: SoundView(h: d.hardware)
            case .copying: CopyingView(h: d.hardware)
            case .everything:
                ScrollView { HStack(alignment: .top, spacing: 40) {
                    VStack(alignment: .leading, spacing: 16) { PictureRows(h: d.hardware) }
                    VStack(alignment: .leading, spacing: 16) { BackgroundRows(h: d.hardware) }
                    VStack(alignment: .leading, spacing: 16) { InterruptRows(h: d.hardware) }
                }.padding(20) }
            }
        }
        .frame(minWidth: 760, maxWidth: .infinity, minHeight: 480, maxHeight: .infinity)
        .navigationTitle("Hardware")
        .navigationSubtitle(machine.isOn ? machine.paused ? "Paused" : "Running" : "The console’s off")
        .toolbar { ToolbarItem(placement: .principal) { Picker("Show", selection: $tab) { ForEach(Tab.allCases) { Text($0.rawValue).tag($0) } }.pickerStyle(.segmented) } }
        .onAppear { d.watchers += 1; d.wantsHardware += 1; d.refresh() }
        .onDisappear { d.watchers -= 1; d.wantsHardware -= 1 }
        .disabled(!machine.isOn)
    }
}

/// Asks for something again and again, while it's looked at.
struct Polling<T: Sendable>: ViewModifier {
    let every: Duration
    let ask: @Sendable (Gba) throws -> T
    let take: (T) -> Void
    func body(content: Content) -> some View {
        content.task(id: Machine.shared.consoles) {
            while !Task.isCancelled {
                if let v = try? await Machine.shared.host?.answer(ask), !Task.isCancelled { take(v) }
                try? await Task.sleep(for: every)
            }
        }
    }
}
extension View {
    func polling<T: Sendable>(_ every: Duration, _ ask: @escaping @Sendable (Gba) throws -> T, _ take: @escaping (T) -> Void) -> some View { modifier(Polling(every: every, ask: ask, take: take)) }
}

private func part(_ h: JSON, _ k: String) -> JSON { h[k] as? JSON ?? [:] }
private func names(_ v: Any?) -> String { let l = v as? [String] ?? []; return l.isEmpty ? "none" : l.joined(separator: ", ") }
private func yes(_ v: Any?) -> Bool { v as? Bool ?? false }

/// What a write to the picture's registers changes.
private enum WriteKind: String, CaseIterable {
    case scroll = "Scrolling", turn = "Turning", window = "Windows", blend = "Blending", other = "The rest"
    init(_ r: Int) {
        self = switch r & 0xFF {
        case 0x10...0x1F: .scroll
        case 0x20...0x3F: .turn
        case 0x40...0x4B: .window
        case 0x50...0x55: .blend
        default: .other
        }
    }
    var colour: Color { switch self { case .scroll: .cyan; case .turn: .green; case .window: .pink; case .blend: .orange; case .other: .white } }
}

/// The last frame, with a dot wherever a register was written.
private struct RasterView: View {
    let h: JSON
    struct Write: Identifiable, Sendable { var id: Int, line: Int, dot: Int, register: Int, name: String, value: Int, dma: Bool }
    struct Shot: Sendable { var image: CGImage?, writes: [Write], total: Int }
    @State private var shot: Shot?
    @State private var dots = 1.0
    @State private var selection: Int?
    var body: some View {
        HSplitView {
            VStack(spacing: 0) {
                GeometryReader { g in
                    ZStack(alignment: .topLeading) {
                        if let s = shot, let i = s.image {
                            Image(decorative: i, scale: 1).resizable().interpolation(.none)
                            Canvas { c, size in
                                let (x, y) = (size.width / 240, size.height / 160)
                                for w in s.writes where w.line < 160 {
                                    // (Those off the right-hand side are between the lines.)
                                    let r = w.id == selection ? 6.0 : 2.5, px = min(Double(w.dot), 240) * x - r
                                    c.fill(Path(ellipseIn: CGRect(x: px, y: (Double(w.line) + 0.5) * y - r, width: r * 2, height: r * 2)), with: .color(WriteKind(w.register).colour))
                                }
                            }.opacity(dots)
                        }
                    }.frame(width: g.size.width, height: g.size.height)
                }.aspectRatio(3 / 2, contentMode: .fit).frame(maxWidth: .infinity, maxHeight: .infinity).background(.black)
                HStack {
                    ForEach(WriteKind.allCases, id: \.self) { k in Label { Text(k.rawValue) } icon: { Circle().fill(k.colour).frame(width: 9, height: 9) }.font(.caption) }
                    Spacer()
                    Slider(value: $dots, in: 0...1) { Text("Dots") }.frame(width: 150)
                }.padding(10)
            }.frame(minWidth: 460, maxWidth: .infinity)
            VStack(alignment: .leading, spacing: 0) {
                VStack(alignment: .leading, spacing: 10) {
                    LayerSwitches()
                    Text(verbatim: "\(shot?.total ?? 0) writes to the picture’s registers last frame").font(.caption).foregroundStyle(.secondary)
                }.padding(12)
                Table(shot?.writes ?? [], selection: $selection) {
                    TableColumn("Line, dot") { w in Text("\(w.line), \(w.dot)").monospacedDigit() }.width(70)
                    TableColumn("Register") { w in Text(w.name) }.width(80)
                    TableColumn("Value") { w in Text(String(format: "%04X", w.value)).monospaced() }.width(44)
                    TableColumn("By") { w in Text(w.dma ? "DMA" : "").foregroundStyle(.secondary) }.width(44)
                }
            }.frame(minWidth: 280, idealWidth: 310, maxWidth: 380)
        }
        .polling(.milliseconds(200), { s in
            let l = s.object("picture_log", ["max": 3000]), p = s.picture()
            let w = (l["changes"] as? [JSON] ?? []).enumerated().map { i, w in
                Write(id: i, line: w["line"] as? Int ?? 0, dot: w["dot"] as? Int ?? 0, register: w["register"] as? Int ?? 0, name: w["name"] as? String ?? "", value: w["value"] as? Int ?? 0, dma: w["dma"] as? Bool ?? false)
            }
            return Shot(image: p.image, writes: w, total: l["total"] as? Int ?? w.count)
        }, { shot = $0 })
        .onDisappear { Machine.shared.host?.send { _ = try? $0.command("options", ["logPicture": false]) } }
    }
}

/// Backgrounds and sprites, to take away and put back.
struct LayerSwitches: View {
    @State private var machine = Machine.shared
    var body: some View {
        ChipGroup("Layers") {
            HStack(spacing: 5) {
                ForEach(Array(["BG0", "BG1", "BG2", "BG3", "Sprites"].enumerated()), id: \.offset) { i, n in
                    let off = machine.hiddenLayers >> i & 1 == 1
                    Button { machine.hide(layers: machine.hiddenLayers ^ 1 << i) } label: { Text(n).font(.caption.bold()).strikethrough(off).foregroundStyle(off ? .red : .primary).padding(.horizontal, 6).padding(.vertical, 4).background(.quaternary, in: RoundedRectangle(cornerRadius: 5)) }
                        .buttonStyle(.plain).help(off ? "Draw \(n) again" : "Don’t draw \(n)")
                }
            }
        }
    }
}

struct PictureRows: View {
    let h: JSON
    var body: some View {
        let p = part(h, "picture"), b = part(p, "blending"), mosaic = part(p, "mosaic"), s = part(h, "sprites"), effect = b["effect"] as? String ?? "none"
        ChipGroup("The Picture") {
            ChipRow("Mode", "\(p["mode"] ?? 0)\(p["mode"] as? Int ?? 0 > 3 ? ", page \(p["page"] ?? 0)" : "")\(yes(p["forcedBlank"]) ? ", blanked" : "")")
            ChipRow("Line, dot", "\(p["line"] ?? 0) of \(p["lines"] ?? 0), \(p["dot"] ?? 0)")
            ChipRow("Frame", "\(p["frame"] ?? 0)")
            ChipRow("Layers", names(p["layers"]))
            ChipRow("Interrupts at line", "\(p["lineInterrupt"] ?? 0)")
            ChipRow("Sprites’ tiles", yes(s["on"]) ? "\(s["mapping"] ?? "")\(yes(s["freeInHBlank"]) ? ", free in H-blank" : "")" : "off")
        }
        ChipGroup("Blending") {
            ChipRow("Effect", effect)
            if effect != "none" {
                ChipRow("On", names(b["first"]))
                if effect == "blend" { ChipRow("With", names(b["second"])) }
                ChipRow("How much", effect == "blend" ? "\((b["amounts"] as? [Int] ?? []).map(String.init).joined(separator: " and ")) of 16" : "\(b["brightness"] ?? 0) of 16")
            }
            ForEach(["backgrounds", "sprites"], id: \.self) { k in
                if let m = mosaic[k] as? [Int], m != [1, 1], m.count == 2 { ChipRow("Mosaic, \(k)", "\(m[0])×\(m[1])") }
            }
        }
        ChipGroup("Windows") {
            let on = (p["windows"] as? [JSON] ?? []).filter { yes($0["on"]) }
            if on.isEmpty { ChipRow("None", "") }
            ForEach(Array(on.enumerated()), id: \.offset) { _, w in
                ChipRow(w["name"] as? String ?? "", names(w["layers"]) + (yes(w["effects"]) ? ", blended" : ""))
                if let x = w["x"] as? [Int], let y = w["y"] as? [Int], x.count == 2, y.count == 2 { ChipRow("", "\(x[0])–\(x[1]), \(y[0])–\(y[1])") }
            }
        }
    }
}

private struct BackgroundRows: View {
    let h: JSON
    var body: some View {
        ForEach(Array((h["backgrounds"] as? [JSON] ?? []).enumerated()), id: \.offset) { _, b in
            let z = b["size"] as? [Int] ?? [0, 0], kind = b["kind"] as? String ?? ""
            ChipGroup("Background \(b["number"] ?? 0)\(yes(b["on"]) ? "" : ", off")") {
                ChipRow("Sort", "\(["text": "ordinary", "affine": "turned and stretched"][kind] ?? kind), \(z[0])×\(z[1]), \(b["colours"] ?? 0) colours")
                if kind != "bitmap" { ChipRow("Map, tiles", "\(hexa(u32(b["map"]))), \(hexa(u32(b["tiles"])))") }
                if let s = b["scroll"] as? [Int], s.count == 2 { ChipRow("Scrolled", "\(s[0]), \(s[1])") }
                if let m = b["matrix"] as? [Int] { ChipRow("PA PB PC PD", m.map { (Double($0) / 256).formatted(.number.precision(.fractionLength(2))) }.joined(separator: "  ")) }
                if let o = b["origin"] as? [Int], o.count == 2 { ChipRow("Starts at", o.map { (Double($0) / 256).formatted(.number.precision(.fractionLength(1))) }.joined(separator: ", ") + (yes(b["wraps"]) ? ", and goes round" : "")) }
                ChipRow("Priority", "\(b["priority"] ?? 0)\(yes(b["mosaic"]) ? ", mosaic" : "")")
            }
        }
    }
}

struct InterruptRows: View {
    let h: JSON
    var body: some View {
        let i = part(h, "interrupts"), l = i["sources"] as? [JSON] ?? [], m = part(h, "memory"), pad = part(h, "pad")
        let which = { (k: String) in names(l.filter { yes($0[k]) }.map { $0["name"] as? String ?? "" }) }
        ChipGroup("Interrupts") {
            ChipRow("Now", yes(i["on"]) ? yes(i["irqOff"]) ? "held off by the processor" : "on" : "off")
            ChipRow("Wanted", which("enabled"))
            ChipRow("Waiting", which("pending"))
        }
        ChipGroup("Buttons") {
            ChipRow("Down", names(pad["buttons"]))
            if yes(pad["interrupt"]) { ChipRow("Interrupts for", "\(yes(pad["all"]) ? "all of" : "any of") \(names(pad["for"]))") }
        }
        ChipGroup("The Cartridge") {
            let rom = m["rom"] as? [[Int]] ?? []
            ChipRow("Clocks, first and next", rom.map { $0.map(String.init).joined(separator: ", ") }.joined(separator: "; "))
            ChipRow("Fetches ahead", yes(m["prefetch"]) ? "yes" : "no")
            ChipRow("Saves in", m["save"] as? String == "" ? "nothing" : m["save"] as? String ?? "")
            ChipRow("BIOS", m["bios"] as? String ?? "")
        }
    }
}

/// The six channels, to look at and to silence.
struct ChannelsView: View {
    let h: JSON
    var compact = false
    static let short = ["1", "2", "Wave", "Noise", "A", "B"]
    var body: some View {
        let l = part(h, "sound")["channels"] as? [JSON] ?? []
        Text("Click a channel to silence it.").font(.caption).foregroundStyle(.secondary)
        HStack(spacing: compact ? 5 : 14) {
            ForEach(Array(l.enumerated()), id: \.offset) { n, v in
                let muted = yes(v["muted"]), level = yes(v["on"]) ? abs(Double(v["level"] as? Int ?? 0)) / (n < 4 ? 15 : 128) : 0
                Button { Machine.shared.mute(voices: l.enumerated().reduce(0) { $0 | (yes($1.element["muted"]) ? 1 << $1.offset : 0) } ^ 1 << n) } label: {
                    VStack(spacing: 3) {
                        ZStack(alignment: .bottom) {
                            RoundedRectangle(cornerRadius: 4).fill(.quaternary)
                            RoundedRectangle(cornerRadius: 4).fill(muted ? Color.gray : n < 4 ? .cyan : .indigo).frame(height: (compact ? 40 : 120) * min(1, max(0, level)))
                        }.frame(height: compact ? 40 : 120)
                        Text(compact ? Self.short[n] : v["name"] as? String ?? "").font(.caption.bold()).lineLimit(1).strikethrough(muted).foregroundStyle(muted ? .red : .primary)
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain).accessibilityLabel("\(v["name"] as? String ?? "")\(muted ? ", silenced" : "")")
            }
        }
    }
}

private struct SoundView: View {
    let h: JSON
    struct Channel: Identifiable { var id: Int, d: JSON }
    var body: some View {
        let s = part(h, "sound")
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                ChannelsView(h: h)
                Grid(alignment: .leading, horizontalSpacing: 26, verticalSpacing: 5) {
                    GridRow { ForEach(["Channel", "Now", "Pitch, or rate", "Volume", "Comes out", "Fed by"], id: \.self) { Text($0).foregroundStyle(.secondary) } }
                    Divider()
                    ForEach((s["channels"] as? [JSON] ?? []).enumerated().map { Channel(id: $0, d: $1) }) { v in
                        let sides = [yes(v.d["left"]) ? "left" : "", yes(v.d["right"]) ? "right" : ""].filter { !$0.isEmpty }
                        GridRow {
                            Text(v.d["name"] as? String ?? "")
                            Text(yes(v.d["on"]) ? "playing" : "quiet").foregroundStyle(yes(v.d["on"]) ? .primary : .secondary)
                            Text(verbatim: "\(Int((v.d["hz"] as? Double ?? 0).rounded())) Hz").monospacedDigit()
                            Text(v.id < 4 ? "\(v.d["volume"] as? Int ?? 0) of \(v.id == 2 ? 16 : 15)" : "\(v.d["volume"] as? Int ?? 0)%").monospacedDigit()
                            Text(sides.isEmpty ? "nowhere" : sides.joined(separator: " and "))
                            Text((v.d["timer"] as? Int).map { "timer \($0), \(v.d["waiting"] as? Int ?? 0) words waiting" } ?? "")
                        }.font(.callout)
                    }
                }
                HStack(alignment: .top, spacing: 40) {
                    ChipGroup("All Together") {
                        ChipRow("Sound", yes(s["on"]) ? "on" : "off")
                        ChipRow("First four’s volume", (s["volume"] as? [Int] ?? []).map(String.init).joined(separator: " left, ") + " right, of 7")
                        ChipRow("Against the last two", "\(s["pulses"] ?? 0)%")
                        ChipRow("Bias", String(format: "0x%03X", s["bias"] as? Int ?? 0))
                        ChipRow("Comes out at", "\(s["rate"] ?? 0) Hz")
                    }.frame(width: 300)
                    ChipGroup("The Wave Channel’s Two Waves") {
                        ForEach(Array((s["waves"] as? [[Int]] ?? []).enumerated()), id: \.offset) { _, w in
                            HStack(alignment: .bottom, spacing: 2) { ForEach(Array(w.enumerated()), id: \.offset) { _, v in Rectangle().fill(.cyan).frame(width: 7, height: 2 + Double(v) * 3) } }.frame(height: 50, alignment: .bottom)
                        }
                    }
                }
            }.padding(20)
        }
    }
}

private struct CopyingView: View {
    let h: JSON
    private func to(_ c: JSON, _ k: String = "to") -> String { c["name"] as? String ?? hexa(u32(c[k])) }
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                ChipGroup("Channels") {
                    Grid(alignment: .leading, horizontalSpacing: 22, verticalSpacing: 5) {
                        GridRow { ForEach(["", "Goes", "From", "", "To", "", "How much", ""], id: \.self) { Text($0).foregroundStyle(.secondary) } }
                        ForEach(Array((h["dma"] as? [JSON] ?? []).enumerated()), id: \.offset) { n, c in
                            let on = yes(c["on"])
                            GridRow {
                                Text("DMA \(n)")
                                Text(on ? c["when"] as? String ?? "" : "off").foregroundStyle(on ? Color.green : .secondary)
                                Text(hexa(u32(c["from"]))).monospaced()
                                Text(c["source"] as? String ?? "").foregroundStyle(.secondary)
                                Text(to(c)).monospaced()
                                Text(c["destination"] as? String ?? "").foregroundStyle(.secondary)
                                Text(verbatim: "\(c["count"] ?? 0) × \(c["size"] ?? 2) bytes").monospacedDigit()
                                Text([yes(c["repeats"]) ? "again and again" : "", yes(c["interrupt"]) ? "interrupts after" : ""].filter { !$0.isEmpty }.joined(separator: ", ")).foregroundStyle(.secondary)
                            }.font(.callout)
                        }
                    }
                }
                ChipGroup("Timers") {
                    Grid(alignment: .leading, horizontalSpacing: 22, verticalSpacing: 5) {
                        ForEach(Array((h["timers"] as? [JSON] ?? []).enumerated()), id: \.offset) { n, t in
                            let on = yes(t["on"])
                            GridRow {
                                Text("Timer \(n)")
                                Text(on ? yes(t["follows"]) ? "counts timer \(n - 1)" : "every \(t["divider"] as? Int ?? 1) clock\(t["divider"] as? Int == 1 ? "" : "s")" : "off").foregroundStyle(on ? Color.green : .secondary)
                                Text(String(format: "at %04X, from %04X", t["count"] as? Int ?? 0, t["reload"] as? Int ?? 0)).monospaced()
                                Text(on && !yes(t["follows"]) ? "\((t["hz"] as? Double ?? 0).formatted(.number.precision(.fractionLength(0...2)))) Hz" : "").monospacedDigit()
                                Text(yes(t["interrupt"]) ? "interrupts" : "").foregroundStyle(.secondary)
                            }.font(.callout)
                        }
                    }
                }
                ChipGroup("Copied Lately") {
                    let l = (h["copies"] as? [JSON] ?? []).prefix(80)
                    if l.isEmpty { Text("Nothing").foregroundStyle(.secondary) }
                    Grid(alignment: .leading, horizontalSpacing: 22, verticalSpacing: 4) {
                        ForEach(Array(l.enumerated()), id: \.offset) { _, c in
                            GridRow {
                                Text(verbatim: "line \(c["line"] ?? 0)").foregroundStyle(.secondary)
                                Text(verbatim: "DMA \(c["channel"] ?? 0)")
                                Text(verbatim: "\(c["count"] ?? 0) × \(c["size"] ?? 2) bytes")
                                Text(hexa(u32(c["from"]))).monospaced()
                                Text("to \(to(c))")
                            }.font(.callout).monospacedDigit()
                        }
                    }
                }
            }.frame(maxWidth: .infinity, alignment: .leading).padding(20)
        }
    }
}
