import GbaKit
import CGtk
import Foundation

/// Video memory as it is now: the backgrounds whole, their tiles, the
/// sprites and the colours.
@MainActor
enum VideoWindow {
    enum Tab: String, CaseIterable { case maps = "Backgrounds", tiles = "Tiles", sprites = "Sprites", colours = "Colours" }
    static func make() -> Window { make(.maps) }
    static func make(_ tab: Tab) -> Window { VideoView(tab).window }
}

@MainActor
private final class VideoView {
    struct Sprite: Equatable, Sendable { var id: Int, x: Int, y: Int, width: Int, height: Int, address: Int, palette: Int, colours: Int, flips: String, visible: Bool }
    struct Ground: Equatable, Sendable { var n: Int, kind: String, scroll: [Int], size: [Int], tiles: Int, colours: Int }
    /// (No mode is before it's been asked.)
    struct Info: Sendable { var mode: Int?, grounds: [Ground] = [], sprites: [Sprite] = [], colours: [Int] = [] }
    private var m: Machine { .shared }
    private var tab: VideoWindow.Tab { didSet { changed() } }
    private var info = Info(), bg = 0, address = VideoView.start, depth = 4, palette = 0, frame = true, chosen = 0
    private var selected: Int?, at: (x: Int, y: Int)?
    private let picture = DotView(), title = WindowTitle("Video Memory"), left = Stack(), right = Stack(), consoleOff = StatusPage(icon: "system-shutdown-symbolic", title: "The console’s off")
    private let facts = FactsView(), sprites = Table(), swatches: DrawingArea, one: DrawingArea, colourFacts = FactsView(), colourNote = Label("", style: "dim-label").xalign(0).wrap()
    private static let start = 0x0600_0000
    private let maps = DropDown([]), palettes = SpinButton(value: 0, range: 0...15), from = Label("", style: "mono").xalign(1), picker = gtk_color_dialog_button_new(gtk_color_dialog_new())!
    private let tilesOf = Button("Look at Its Tiles"), depths = DropDown(["16", "256"])
    private var paletteRow: Widget!
    private var settingColour = false
    private(set) var window: Window!
    private var tabs: ToggleGroup!

    init(_ t: VideoWindow.Tab) {
        tab = t
        weak var me: VideoView?
        swatches = DrawingArea { c, w, h in me?.drawColours(c, w, h) }
        one = DrawingArea(height: 70) { c, w, h in if let me { c.paint(Paint(me.colour)); c.roundedRectangle(0, 0, w, h, radius: 8); c.fill() } }
        me = self
        picture.zoom = 2
        picture.over = { [unowned self] c, dot, _ in over(c, dot) }
        left.add(ScrolledWindow(picture.area.align(horizontal: GTK_ALIGN_CENTER, vertical: GTK_ALIGN_CENTER).margin(16)), name: "picture").add(swatches.margin(20), name: "colours").expand()
        left.style("video-back")
        sides()
        let zooms = [0.5, 1, 2, 3, 4], zoom = DropDown(zooms.map { "\($0.formatted())×" }, selected: 2) { [unowned self] in picture.zoom = zooms[$0] }.tooltip("Zoom")
        tabs = ToggleGroup(VideoWindow.Tab.allCases.map(\.rawValue), selected: VideoWindow.Tab.allCases.firstIndex(of: t)!) { [unowned self] in tab = VideoWindow.Tab.allCases[$0] }
        let copy = Button(icon: "edit-copy-symbolic") { [unowned self] in if let i = picture.image?.png { Clipboard.setPNG(i) } }.tooltip("Copy the picture")
        let both = Paned(.horizontal, start: left, end: right.size(width: 310), position: 700).resizes(start: true, end: false)
        let bar = HeaderBar(title: title).start(tabs).end(copy).end(zoom)
        window = toolWindow("Video Memory", 1040, 700, header: bar, Overlay(both) { consoleOff }.expand())
        window.minimumSize(width: 820, height: 480)
        window.keep(self)

        let motion = MotionController()
        motion.onMotion { [unowned self] x, y in at = picture.dot(x, y); say() }
        motion.onLeave { [unowned self] in at = nil; say() }
        picture.area.add(motion)
        picture.area.onClick { [unowned self] _, x, y in
            guard tab == .sprites, let d = picture.dot(x, y) else { return }
            selected = sprite(at: d)
            sprites.select([selected!])
            picture.area.queueDraw()
        }
        swatches.onClick { [unowned self] _, x, y in
            if let (_, n) = places(Double(swatches.width), Double(swatches.height)).first(where: { $0.0.contains(CGPoint(x: x, y: y)) }) { chosen = n; settle() }
        }
        window.track { [unowned self] in
            _ = m.consoles
            (info, selected, address, palette) = (Info(), nil, Self.start, 0)
            palettes.value = 0
            consoleOff.isVisible = !m.isOn
            picture.show(nil)
            say()
        }
        poll(both, { Machine.shared.paused ? 300 : 100 }, { [unowned self] in
            let (w, a) = what
            return { s in (w, a, Self.draw(s, w, a), Self.look(s)) }
        }) { [unowned self] (w: String, a: [String: Int], i: CGImage?, n: Info) in
            // (Something else may have been asked for since.)
            guard w == what.0, a == what.1 else { return }
            if tab != .colours { picture.show(i) }
            let old = info.sprites
            info = n
            if !n.grounds.isEmpty, !n.grounds.contains(where: { $0.n == bg }) { bg = n.grounds[0].n }
            if n.sprites != old { sprites.reload(count: n.sprites.count) }
            settle()
        }
        changed()
    }

    private var what: (String, [String: Int]) {
        switch tab {
        case .maps: ("map", ["bg": bg])
        case .tiles: ("tiles", ["address": address, "depth": depth, "palette": palette, "columns": 32, "rows": 32])
        case .sprites: ("sprites", [:])
        case .colours: ("palette", [:])
        }
    }
    nonisolated private static func draw(_ s: Gba, _ what: String, _ a: [String: Int]) -> CGImage? {
        s.picture(of: what, a).flatMap { CGImage.pixels($0.pixels, width: $0.width, height: $0.height, alpha: true) }
    }
    nonisolated private static func look(_ s: Gba) -> Info {
        let h = s.object("hardware")
        var i = Info(mode: (h["picture"] as? JSON)?["mode"] as? Int)
        i.grounds = (h["backgrounds"] as? [JSON] ?? []).map { Ground(n: $0["number"] as? Int ?? 0, kind: $0["kind"] as? String ?? "", scroll: $0["scroll"] as? [Int] ?? [], size: $0["size"] as? [Int] ?? [256, 256], tiles: $0["tiles"] as? Int ?? 0, colours: $0["colours"] as? Int ?? 16) }
        i.sprites = s.list("sprites").map { d in
            let n = { (k: String) in d[k] as? Int ?? 0 }
            let f = (d["flipX"] as? Bool == true ? "↔" : "") + (d["flipY"] as? Bool == true ? "↕" : "")
            return Sprite(id: n("number"), x: n("x"), y: n("y"), width: n("width"), height: n("height"), address: n("address"), palette: n("palette"), colours: n("colours"), flips: f, visible: d["visible"] as? Bool ?? false)
        }
        i.colours = (s.picture(of: "palette")?.pixels ?? []).map { Int($0 & 0xFF) << 16 | Int($0 & 0xFF00) | Int($0 >> 16 & 0xFF) }
        return i
    }

    /// Another tab, or another thing in it.
    private func changed() {
        at = nil
        left.visible = tab == .colours ? "colours" : "picture"
        right.visible = tab.rawValue
        picture.show(nil)
        settle()
    }
    private var ground: Ground? { info.grounds.first { $0.n == bg } }
    /// How big each sprite's place is in the picture of them all: sixteen across, and eight down.
    private var cell: (w: Int, h: Int) { (max(1, (picture.image?.width ?? 0) / 16), max(1, (picture.image?.height ?? 0) / 8)) }
    private func sprite(at d: (x: Int, y: Int)) -> Int { min(127, d.y / cell.h * 16 + d.x / cell.w) }
    private var mode: String { info.mode.map { "Mode \($0)" } ?? "" }
    private func say() {
        title.subtitle = !m.isOn ? "" : at.map { p in
            switch tab {
            case .tiles: let n = p.y / 8 * 32 + p.x / 8; return String(format: "Tile %d, at %08X", n, address + n * depth * 8)
            case .sprites: return "Sprite \(sprite(at: p))"
            default: return "\(p.x), \(p.y)"
            }
        } ?? mode
        window?.title = title.subtitle.isEmpty ? "Video Memory" : "Video Memory: \(mode)"
    }
    /// Brings everything at the side up to date.
    private func settle() {
        say()
        picture.area.queueDraw()
        switch tab {
        case .maps:
            if !info.grounds.isEmpty { maps.setItems(info.grounds.map { "\($0.n)" }, selected: info.grounds.firstIndex { $0.n == bg } ?? 0) }
            facts.show([ground.map { b in Facts("Background \(b.n)", [("Colours", "\(b.colours)"), ("Size", "\(b.size[0]) × \(b.size[1])"), ("Sort", ["text": "Ordinary", "affine": "Turned and stretched", "bitmap": "A bitmap"][b.kind] ?? b.kind),
                                                                       b.scroll.count == 2 ? ("Scrolled", "\(b.scroll[0]), \(b.scroll[1])") : nil]) }])
            tilesOf.isVisible = ground.map { $0.kind != "bitmap" } ?? false
        case .tiles:
            depths.selected = depth == 8 ? 1 : 0
            from.text = hexa(UInt32(address))
            paletteRow.isVisible = depth == 4
        case .sprites: break
        case .colours:
            let c = colour, (r, g, b) = (c >> 16 & 255, c >> 8 & 255, c & 255)
            colourFacts.show([Facts("Colour \(chosen)", [("Red, green, blue", "\(r >> 3), \(g >> 3), \(b >> 3)"), ("As it’s kept", String(format: "%04X", r >> 3 | (g >> 3) << 5 | (b >> 3) << 10))])])
            colourNote.text = chosen < 256 ? "The first 256 are the backgrounds’: palette \(chosen / 16)." : "The last 256 are the sprites’: palette \(chosen / 16 - 16)."
            var v = GdkRGBA(red: Float(r) / 255, green: Float(g) / 255, blue: Float(b) / 255, alpha: 1)
            settingColour = true
            if let now = gtk_color_dialog_button_get_rgba(cast(picker)), gdk_rgba_equal(now, &v) == 0 { gtk_color_dialog_button_set_rgba(cast(picker), &v) }
            settingColour = false
            swatches.queueDraw()
            one.queueDraw()
        }
    }

    /// What of the background's on the screen: it goes round. Or the sprite that's chosen.
    private func over(_ c: Cairo, _ dot: Double) {
        guard let i = picture.image else { return }
        if tab == .maps, frame, let g = ground, g.kind == "text" {
            let x = g.scroll.count == 2 ? g.scroll[0] % i.width : 0, y = g.scroll.count == 2 ? g.scroll[1] % i.height : 0
            c.rectangle(0, 0, Double(i.width) * dot, Double(i.height) * dot)
            c.clip()
            c.color(1, 0.85, 0.1)
            for n in 0..<4 {
                c.rectangle(Double(x - n % 2 * i.width) * dot + 0.75, Double(y - n / 2 * i.height) * dot + 0.75, 240 * dot - 1.5, 160 * dot - 1.5)
                c.stroke(width: 1.5)
            }
        }
        if tab == .sprites, let n = selected {
            let (w, h) = (Double(cell.w) * dot, Double(cell.h) * dot)
            c.accent()
            c.rectangle(Double(n % 16) * w + 1, Double(n / 16) * h + 1, w - 2, h - 2)
            c.stroke(width: 2)
        }
    }

    // MARK: Colours

    private var colour: Int { info.colours.indices.contains(chosen) ? info.colours[chosen] : 0 }
    /// Sixteen to a line, and as big as leaves room for them all.
    private func places(_ w: Double, _ h: Double) -> [(CGRect, Int)] {
        let across = (w + 3) / 16 - 3, down = min(across / 2.6, (h + 3) / Double(max(1, (info.colours.count + 15) / 16)) - 3)
        return info.colours.indices.map { n in (CGRect(x: Double(n % 16) * (across + 3), y: Double(n / 16) * (down + 3), width: across, height: down), n) }
    }
    private func drawColours(_ c: Cairo, _ w: Double, _ h: Double) {
        for (r, n) in places(w, h) {
            c.paint(Paint(info.colours[n]))
            c.roundedRectangle(r.minX, r.minY, r.width, r.height, radius: 3)
            c.fill()
            if n == chosen { c.color(1, 1, 1); c.roundedRectangle(r.minX + 1.25, r.minY + 1.25, r.width - 2.5, r.height - 2.5, radius: 3); c.stroke(width: 2.5) }
        }
    }

    // MARK: The side

    private func sides() {
        func note(_ s: String) -> Widget { Label(s, style: "dim-label").xalign(0).wrap() }
        func page(_ w: [Widget]) -> Widget { ScrolledWindow(Box(.vertical, spacing: 14) { w }.margin(16), horizontal: GTK_POLICY_NEVER) }
        func line(_ n: String, _ w: Widget) -> Widget { Box(.horizontal, spacing: 8) { Label(n).xalign(0).expand(horizontal: true); w } }
        maps.object.onChange("selected") { [unowned self] in if info.grounds.indices.contains(maps.selected), bg != info.grounds[maps.selected].n { bg = info.grounds[maps.selected].n; changed() } }
        depths.object.onChange("selected") { [unowned self] in depth = depths.selected == 1 ? 8 : 4; settle() }
        tilesOf.onClicked { [unowned self] in
            guard let b = ground else { return }
            (depth, address, palette) = (b.colours == 256 ? 8 : 4, b.tiles, 0)
            palettes.value = 0
            tabs.selected = 1
        }
        palettes.object.on("value-changed") { [unowned self] in palette = Int(palettes.value) }
        right.add(page([line("Background", maps), facts.box, tilesOf.align(horizontal: GTK_ALIGN_START), CheckButton("Show what’s on the screen", isOn: true) { [unowned self] in frame = $0; picture.area.queueDraw() }, ChipsWindow.layers(),
                        note("The yellow frame’s where the screen is as the picture ends: a program can move it on the way down.")]), name: VideoWindow.Tab.maps.rawValue)
        // (Up to the last block, or the last row.)
        func stepper(_ name: String, to last: Int, _ by: @escaping () -> Int) -> Widget {
            func step(_ icon: String, _ way: Int, _ help: String) -> Button {
                Button(icon: icon) { [unowned self] in address = min(max(Self.start, address + way * by()), last); settle() }.tooltip(help)
            }
            return line(name, Box(.horizontal) { step("list-remove-symbolic", -1, "Back"); step("list-add-symbolic", 1, "On") }.linked())
        }
        paletteRow = line("Palette", palettes)
        right.add(page([line("Colours", depths), line("From", from), stepper("A block of 16K", to: 0x0601_4000) { 0x4000 }, stepper("A row", to: 0x0601_7C00) { [unowned self] in depth * 256 }, paletteRow,
                        note("The first four blocks are the backgrounds’. The last two are the sprites’, and are drawn in their colours.")]), name: "Tiles")
        let s = { [unowned self] (n: Int) in info.sprites.indices.contains(n) ? info.sprites[n] : Sprite(id: 0, x: 0, y: 0, width: 0, height: 0, address: 0, palette: 0, colours: 0, flips: "", visible: false) }
        sprites.column("", width: 34) { "\(s($0).id)" }
        sprites.column("Where", width: 80) { "\(s($0).x), \(s($0).y)" + (s($0).visible ? "" : " –") }
        sprites.column("Size", width: 62) { "\(s($0).width)×\(s($0).height)" }
        sprites.column("Tile", width: 58, monospace: true) { String(format: "%05X", s($0).address & 0x1FFFF) }
        sprites.column("Pal", width: 38) { s($0).colours == 256 ? "all" : "\(s($0).palette)" }
        sprites.column("", width: 34) { s($0).flips }
        sprites.onSelectionChanged { [unowned self] in if let n = $0.first { selected = n; picture.area.queueDraw() } }
        right.add(ScrolledWindow(sprites), name: "Sprites")
        GObjectRef(picker).onChange("rgba") { [unowned self] in
            guard !settingColour, let c = gtk_color_dialog_button_get_rgba(cast(picker))?.pointee else { return }
            let v = [c.red, c.green, c.blue].enumerated().reduce(0) { $0 | Int(($1.element * 31).rounded()) << ($1.offset * 5) }
            m.debugger.run("poke", ["space": "palette", "address": chosen * 2, "value": v, "size": 2])
        }
        right.add(page([one, colourFacts.box, Widget(cast(picker) as WidgetPointer).tooltip("Change it"), colourNote]), name: "Colours")
    }
}
