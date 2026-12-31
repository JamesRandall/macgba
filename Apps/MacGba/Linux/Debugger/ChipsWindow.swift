import GbaKit
import CGtk
import Foundation

/// Everything inside: the picture and what changes on its way down, the
/// sound, and what's being copied.
@MainActor
enum ChipsWindow {
    enum Tab: String, CaseIterable { case raster = "Raster", sound = "Sound", copying = "DMA and Timers", everything = "The Rest" }
    private static var m: Machine { .shared }
    private static var d: DebuggerModel { m.debugger }

    static func make() -> Window { make(.raster) }
    static func make(_ tab: Tab) -> Window {
        let tabs = Tabs([(Tab.raster.rawValue, RasterView().widget), (Tab.sound.rawValue, sound()), (Tab.copying.rawValue, copying()), (Tab.everything.rawValue, everything())], selected: Tab.allCases.firstIndex(of: tab)!)
        let title = WindowTitle("Hardware")
        let w = toolWindow("Hardware", 1040, 700, header: HeaderBar(title: title).start(tabs.group), tabs.stack)
        w.minimumSize(width: 820, height: 480)
        w.track { title.subtitle = m.isOn ? m.paused ? "Paused" : "Running" : "The console’s off"; tabs.stack.isEnabled = m.isOn }
        d.watchers += 1
        d.wantsHardware += 1
        d.refresh()
        w.onDestroy { d.watchers -= 1; d.wantsHardware -= 1 }
        return w
    }

    /// The hardware, whenever there's more of it.
    private static func follow(_ w: Widget, _ show: @escaping @MainActor (JSON) -> Void) { w.track { _ = d.hardwareNumber; show(d.hardware) } }
    private static func page(_ w: Widget) -> Widget { ScrolledWindow(w.margin(20)) }

    /// The debugger's, at its side.
    static func little() -> Widget {
        let a = FactsView(), b = FactsView()
        let box = Box(.vertical, spacing: 16) {
            Button("All the Hardware…").action("app.hardware").align(horizontal: GTK_ALIGN_START)
            a.box
            Box(.vertical, spacing: 5) { Label("Sound", style: "heading").xalign(0); channels(compact: true) }
            b.box
        }
        follow(box) { a.show(picture($0)); b.show(interrupts($0)) }
        box.onMap { d.wantsHardware += 1; d.refresh() }
        box.onUnmap { d.wantsHardware -= 1 }
        return ScrolledWindow(box.margin(14), horizontal: GTK_POLICY_NEVER)
    }
    private static func everything() -> Widget {
        let all = [FactsView(), FactsView(), FactsView()], b = Box(.horizontal, spacing: 40) { all.map { $0.box.align(vertical: GTK_ALIGN_START) } }.homogeneous()
        follow(b) { all[0].show(picture($0)); all[1].show(backgrounds($0)); all[2].show(interrupts($0)) }
        return page(b)
    }

    // MARK: Facts

    static func part(_ h: JSON, _ k: String) -> JSON { h[k] as? JSON ?? [:] }
    static func names(_ v: Any?) -> String { let l = v as? [String] ?? []; return l.isEmpty ? "none" : l.joined(separator: ", ") }
    static func yes(_ v: Any?) -> Bool { v as? Bool ?? false }

    static func picture(_ h: JSON) -> [Facts?] {
        let p = part(h, "picture"), b = part(p, "blending"), mosaic = part(p, "mosaic"), s = part(h, "sprites"), effect = b["effect"] as? String ?? "none"
        let on = (p["windows"] as? [JSON] ?? []).filter { yes($0["on"]) }
        return [Facts("The Picture", [
            ("Mode", "\(p["mode"] ?? 0)\(p["mode"] as? Int ?? 0 > 3 ? ", page \(p["page"] ?? 0)" : "")\(yes(p["forcedBlank"]) ? ", blanked" : "")"),
            ("Line, dot", "\(p["line"] ?? 0) of \(p["lines"] ?? 0), \(p["dot"] ?? 0)"),
            ("Frame", "\(p["frame"] ?? 0)"),
            ("Layers", names(p["layers"])),
            ("Interrupts at line", "\(p["lineInterrupt"] ?? 0)"),
            ("Sprites’ tiles", yes(s["on"]) ? "\(s["mapping"] ?? "")\(yes(s["freeInHBlank"]) ? ", free in H-blank" : "")" : "off")]),
        Facts("Blending", [("Effect", effect)] + (effect == "none" ? [] : [
            ("On", names(b["first"])),
            effect == "blend" ? ("With", names(b["second"])) : nil,
            ("How much", effect == "blend" ? "\((b["amounts"] as? [Int] ?? []).map(String.init).joined(separator: " and ")) of 16" : "\(b["brightness"] ?? 0) of 16")])
            + ["backgrounds", "sprites"].map { k in (mosaic[k] as? [Int]).flatMap { m in m != [1, 1] && m.count == 2 ? ("Mosaic, \(k)", "\(m[0])×\(m[1])") : nil } }),
        Facts("Windows", on.isEmpty ? [("None", "")] : on.flatMap { w -> [(String, String)?] in
            let x = w["x"] as? [Int] ?? [], y = w["y"] as? [Int] ?? []
            return [(w["name"] as? String ?? "", names(w["layers"]) + (yes(w["effects"]) ? ", blended" : "")), x.count == 2 && y.count == 2 ? ("", "\(x[0])–\(x[1]), \(y[0])–\(y[1])") : nil]
        })]
    }
    static func backgrounds(_ h: JSON) -> [Facts?] {
        (h["backgrounds"] as? [JSON] ?? []).map { b in
            let z = b["size"] as? [Int] ?? [0, 0], kind = b["kind"] as? String ?? "", at = b["scroll"] as? [Int] ?? [], o = b["origin"] as? [Int] ?? []
            return Facts("Background \(b["number"] ?? 0)\(yes(b["on"]) ? "" : ", off")", [
                ("Sort", "\(["text": "ordinary", "affine": "turned and stretched"][kind] ?? kind), \(z[0])×\(z[1]), \(b["colours"] ?? 0) colours"),
                kind != "bitmap" ? ("Map, tiles", "\(hexa(u32(b["map"]))), \(hexa(u32(b["tiles"])))") : nil,
                at.count == 2 ? ("Scrolled", "\(at[0]), \(at[1])") : nil,
                (b["matrix"] as? [Int]).map { ("PA PB PC PD", $0.map { (Double($0) / 256).formatted(.number.precision(.fractionLength(2))) }.joined(separator: "  ")) },
                o.count == 2 ? ("Starts at", o.map { (Double($0) / 256).formatted(.number.precision(.fractionLength(1))) }.joined(separator: ", ") + (yes(b["wraps"]) ? ", and goes round" : "")) : nil,
                ("Priority", "\(b["priority"] ?? 0)\(yes(b["mosaic"]) ? ", mosaic" : "")")])
        }
    }
    static func interrupts(_ h: JSON) -> [Facts?] {
        let i = part(h, "interrupts"), l = i["sources"] as? [JSON] ?? [], m = part(h, "memory"), pad = part(h, "pad"), rom = m["rom"] as? [[Int]] ?? []
        let which = { (k: String) in names(l.filter { yes($0[k]) }.map { $0["name"] as? String ?? "" }) }
        return [Facts("Interrupts", [("Now", yes(i["on"]) ? yes(i["irqOff"]) ? "held off by the processor" : "on" : "off"), ("Wanted", which("enabled")), ("Waiting", which("pending"))]),
                Facts("Buttons", [("Down", names(pad["buttons"])), yes(pad["interrupt"]) ? ("Interrupts for", "\(yes(pad["all"]) ? "all of" : "any of") \(names(pad["for"]))") : nil]),
                Facts("The Cartridge", [("Clocks, first and next", rom.map { $0.map(String.init).joined(separator: ", ") }.joined(separator: "; ")), ("Fetches ahead", yes(m["prefetch"]) ? "yes" : "no"),
                                        ("Saves in", m["save"] as? String == "" ? "nothing" : m["save"] as? String ?? ""), ("BIOS", m["bios"] as? String ?? "")])]
    }

    // MARK: Switches

    static let layerNames = ["BG0", "BG1", "BG2", "BG3", "Sprites"]
    /// Backgrounds and sprites, to take away and put back.
    static func layers() -> Widget {
        Box(.vertical, spacing: 5) {
            Label("Layers", style: "heading").xalign(0)
            Box(.horizontal, spacing: 5) {
                for (i, n) in layerNames.enumerated() {
                    let l = Label(n, style: "caption-heading"), b = Button(child: l) { m.hide(layers: m.hiddenLayers ^ 1 << i) }
                    b.track { let off = m.hiddenLayers >> i & 1 == 1; l.setStyle("off", off); b.tooltip(off ? "Draw \(n) again" : "Don’t draw \(n)") }
                }
            }
        }
    }

    private static let short = ["1", "2", "Wave", "Noise", "A", "B"]
    /// The six channels, to look at and to silence.
    static func channels(compact: Bool) -> Widget {
        let row = Box(.horizontal, spacing: compact ? 5 : 14).homogeneous()
        var bars: [(area: DrawingArea, label: Label, button: Button)] = [], levels: [(Double, Bool)] = [], names: [String] = []
        follow(row) { h in
            let l = part(h, "sound")["channels"] as? [JSON] ?? [], new = l.map { $0["name"] as? String ?? "" }
            levels = l.enumerated().map { n, v in (yes(v["on"]) ? min(1, abs(Double(v["level"] as? Int ?? 0)) / (n < 4 ? 15 : 128)) : 0, yes(v["muted"])) }
            if new != names {
                names = new
                row.removeAll()
                bars = new.enumerated().map { n, name in
                    let area = DrawingArea(width: 36, height: compact ? 40 : 120) { c, w, h in
                        guard levels.indices.contains(n) else { return }
                        c.color(0.5, 0.5, 0.5, 0.2); c.roundedRectangle(0, 0, w, h, radius: 4); c.fill()
                        let up = h * levels[n].0
                        if up > 0 { if levels[n].1 { c.color(0.5, 0.5, 0.5) } else { c.paint(n < 4 ? Ink.cyan : Look.indigo) }; c.roundedRectangle(0, h - up, w, up, radius: min(4, up / 2)); c.fill() }
                    }
                    let label = Label(compact && short.indices.contains(n) ? short[n] : name, style: "caption-heading")
                    let b = Button(child: Box(.vertical, spacing: 3) { area; label }) { m.mute(voices: levels.enumerated().reduce(0) { $0 | ($1.element.1 ? 1 << $1.offset : 0) } ^ 1 << n) }.style("flat")
                    row.append(b)
                    return (area, label, b)
                }
            }
            for (n, b) in bars.enumerated() { b.area.queueDraw(); b.label.setStyle("off", levels[n].1); b.button.accessibleLabel(names[n] + (levels[n].1 ? ", silenced" : "")) }
        }
        return Box(.vertical, spacing: 6) { Label("Click a channel to silence it.", style: "caption", "dim-label").xalign(0); row }
    }

    // MARK: Sound, and copying

    private static func sound() -> Widget {
        let table = WordTable(), all = FactsView()
        var waves: [[Int]] = []
        let wave = (0..<2).map { n in
            DrawingArea(width: 300, height: 50) { c, _, h in
                guard waves.indices.contains(n) else { return }
                c.paint(Ink.cyan)
                for (i, v) in waves[n].enumerated() { let up = 2 + Double(v) * 3; c.rectangle(Double(i) * 9, h - up, 7, up) }
                c.fill()
            }
        }
        let b = Box(.vertical, spacing: 18) {
            channels(compact: false)
            table.grid
            Box(.horizontal, spacing: 40) { all.box.size(width: 300).align(vertical: GTK_ALIGN_START); Box(.vertical, spacing: 5) { Label("The Wave Channel’s Two Waves", style: "heading").xalign(0); wave } }
        }
        follow(b) { h in
            let s = part(h, "sound")
            table.show([["Channel", "Now", "Pitch, or rate", "Volume", "Comes out", "Fed by"]] + (s["channels"] as? [JSON] ?? []).enumerated().map { n, v in
                let sides = [yes(v["left"]) ? "left" : "", yes(v["right"]) ? "right" : ""].filter { !$0.isEmpty }
                return [v["name"] as? String ?? "", yes(v["on"]) ? "playing" : "quiet", "\(Int((v["hz"] as? Double ?? 0).rounded())) Hz", n < 4 ? "\(v["volume"] as? Int ?? 0) of \(n == 2 ? 16 : 15)" : "\(v["volume"] as? Int ?? 0)%",
                        sides.isEmpty ? "nowhere" : sides.joined(separator: " and "), (v["timer"] as? Int).map { "timer \($0), \(v["waiting"] as? Int ?? 0) words waiting" } ?? ""]
            })
            all.show([Facts("All Together", [("Sound", yes(s["on"]) ? "on" : "off"), ("First four’s volume", (s["volume"] as? [Int] ?? []).map(String.init).joined(separator: " left, ") + " right, of 7"),
                                              ("Against the last two", "\(s["pulses"] ?? 0)%"), ("Bias", String(format: "0x%03X", s["bias"] as? Int ?? 0)), ("Comes out at", "\(s["rate"] ?? 0) Hz")])])
            waves = s["waves"] as? [[Int]] ?? []
            wave.forEach { $0.queueDraw() }
        }
        return page(b)
    }

    private static func to(_ c: JSON) -> String { c["name"] as? String ?? hexa(u32(c["to"])) }
    private static func copying() -> Widget {
        let dma = WordTable(), timers = WordTable(headed: false), lately = WordTable(headed: false)
        func group(_ n: String, _ t: WordTable) -> Widget { Box(.vertical, spacing: 6) { Label(n, style: "heading").xalign(0); t.grid } }
        let b = Box(.vertical, spacing: 22) { group("Channels", dma); group("Timers", timers); group("Copied Lately", lately) }
        follow(b) { h in
            dma.show([["", "Goes", "From", "", "To", "", "How much", ""]] + (h["dma"] as? [JSON] ?? []).enumerated().map { n, c in
                ["DMA \(n)", yes(c["on"]) ? c["when"] as? String ?? "" : "off", hexa(u32(c["from"])), c["source"] as? String ?? "", to(c), c["destination"] as? String ?? "", "\(c["count"] ?? 0) × \(c["size"] ?? 2) bytes",
                 [yes(c["repeats"]) ? "again and again" : "", yes(c["interrupt"]) ? "interrupts after" : ""].filter { !$0.isEmpty }.joined(separator: ", ")]
            })
            timers.show((h["timers"] as? [JSON] ?? []).enumerated().map { n, t in
                let on = yes(t["on"]), follows = yes(t["follows"]), every = t["divider"] as? Int ?? 1
                return ["Timer \(n)", on ? follows ? "counts timer \(n - 1)" : "every \(every) clock\(every == 1 ? "" : "s")" : "off", String(format: "at %04X, from %04X", t["count"] as? Int ?? 0, t["reload"] as? Int ?? 0),
                        on && !follows ? "\((t["hz"] as? Double ?? 0).formatted(.number.precision(.fractionLength(0...2)))) Hz" : "", yes(t["interrupt"]) ? "interrupts" : ""]
            })
            let l = (h["copies"] as? [JSON] ?? []).prefix(80)
            lately.show(l.isEmpty ? [["Nothing"]] : l.map { c in ["line \(c["line"] ?? 0)", "DMA \(c["channel"] ?? 0)", "\(c["count"] ?? 0) × \(c["size"] ?? 2) bytes", hexa(u32(c["from"])), "to \(to(c))"] })
        }
        return page(b)
    }
}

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
    var paint: Paint { switch self { case .scroll: Ink.cyan; case .turn: Paint(0.3, 0.85, 0.4); case .window: Ink.pink; case .blend: Paint(1, 0.6, 0.1); case .other: Paint(1, 1, 1) } }
}

/// The last frame, with a dot wherever a register was written.
@MainActor
private final class RasterView {
    struct Write: Equatable, Sendable { var line: Int, dot: Int, register: Int, name: String, value: Int, dma: Bool }
    struct Shot: Sendable { var image: CGImage?, writes: [Write], total: Int }
    private var writes: [Write] = [], selected: Int?, strength = 1.0
    private let picture = DotView(), table = Table(), total = Label("", style: "caption", "dim-label").xalign(0).wrap()
    private(set) var widget: Widget!

    init() {
        picture.area.expand()
        picture.over = { [unowned self] c, x, y in
            for (i, w) in writes.enumerated() where w.line < 160 {
                // (Those off the right-hand side are between the lines.)
                c.paint(WriteKind(w.register).paint, strength)
                c.circle(min(Double(w.dot), 240) * x, (Double(w.line) + 0.5) * y, radius: i == selected ? 6 : 2.5)
                c.fill()
            }
        }
        let key = WrapBox(spacing: 12)
        for k in WriteKind.allCases {
            key.append(Box(.horizontal, spacing: 5) { DrawingArea(width: 9, height: 9) { c, _, _ in c.color(0, 0, 0, 0.4); c.circle(4.5, 4.5, radius: 4.5); c.fill(); c.paint(k.paint); c.circle(4.5, 4.5, radius: 3.7); c.fill() }.align(vertical: GTK_ALIGN_CENTER); Label(k.rawValue, style: "caption") })
        }
        let dots = Scale(value: 1, range: 0...1, step: 0.05) { [unowned self] in strength = $0; picture.area.queueDraw() }.drawValue(false).size(width: 130).tooltip("Dots")
        table.column("Line, dot", width: 90) { [unowned self] in "\(writes[$0].line), \(writes[$0].dot)" }
        table.column("Register", expand: true) { [unowned self] in writes[$0].name }
        table.column("Value", width: 60, monospace: true) { [unowned self] in String(format: "%04X", writes[$0].value) }
        table.column("By", width: 50) { [unowned self] in writes[$0].dma ? "DMA" : "" }
        table.onSelectionChanged { [unowned self] in selected = $0.first; picture.area.queueDraw() }
        let left = Box(.vertical) { picture.area.style("screen"); Box(.horizontal, spacing: 12) { key.expand(horizontal: true); dots }.margin(10) }
        let right = Box(.vertical) { Box(.vertical, spacing: 10) { ChipsWindow.layers(); total }.margin(12); ScrolledWindow(table).expand() }.size(width: 310)
        widget = Paned(.horizontal, start: left, end: right, position: 700).resizes(start: true, end: false).keep(self)
        poll(widget, { 200 }, { { s in
            let l = s.object("picture_log", ["max": 3000]), p = s.picture()
            let w = (l["changes"] as? [JSON] ?? []).map { w in Write(line: w["line"] as? Int ?? 0, dot: w["dot"] as? Int ?? 0, register: w["register"] as? Int ?? 0, name: w["name"] as? String ?? "", value: w["value"] as? Int ?? 0, dma: w["dma"] as? Bool ?? false) }
            return Shot(image: p.image, writes: w, total: l["total"] as? Int ?? w.count)
        } }) { [unowned self] (s: Shot) in
            total.text = "\(s.total) writes to the picture’s registers last frame"
            if s.writes != writes { writes = s.writes; table.reload(count: writes.count) }
            picture.show(s.image)
        }
        widget.onUnmap { Machine.shared.host?.send { _ = try? $0.command("options", ["logPicture": false]) } }
    }
}
