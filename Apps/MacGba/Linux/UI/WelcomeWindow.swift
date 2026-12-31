import GbaKit
import CGtk
import Foundation

/// The first thing MacGba shows (unless Preferences says otherwise): its
/// three parts, the console, the Game Library and the debugger, and things
/// worth trying.
@MainActor
enum WelcomeWindow {
    private static var m: Machine { .shared }
    private static func go(_ run: () -> Void) { run(); Windows.dismiss(.welcome) }
    private static func play(_ n: Int) { if let u = Included.all[n].url { m.open(u) } }

    static func make() -> Window {
        let hero = Box(.horizontal, spacing: 32) {
            Box(.vertical, spacing: 12) {
                Label("Welcome to", style: "title-2", "dim-label").xalign(0)
                Label(App.name, style: "hero").xalign(0)
                Label("The Game Boy Advance, on your computer’s bigger screen. Put a cartridge in and play, look through your library, or take the whole machine apart while it runs.", style: "title-4", "dim-label").xalign(0).wrap().maxWidthChars(48)
                LittleButtons.make(20).align(horizontal: GTK_ALIGN_START)
            }.expand(horizontal: true).align(vertical: GTK_ALIGN_CENTER)
            LittleWorld.make().align(vertical: GTK_ALIGN_CENTER)
        }
        let cards = Box(.horizontal, spacing: 18) {
            card("first", "The Console", "Everything saves as it should, even the clock in the cartridge. Plug in a controller, or play from the keyboard, and rewind when it goes wrong.", Art.cartridge()) {
                if let g = GameLibrary.shared.recent.first { Button("Continue \(g.title)") { go { m.open(g.url, resume: m.hasResume(g.url)) } }.tooltip("Pick up where you left off") }
                Button("Try a Demo") { go { play(0) } }.tooltip("One of the programs that come with \(App.name)")
                Button("Open a Cartridge…") { m.openCartridge() }.style("first").tooltip("A ROM: GBA, AGB, BIN, MB or ELF, zipped or not. Or ARM source")
            }
            card("second", "Game Library", "Drag in your ROMs, or a whole folder of them, and they’re sorted, named and ready. With the GBA Classics, a Top 25 to look out on your shelves.", Art.covers()) {
                Button("Browse Games") { go { Windows.open(.library) } }.style("second")
            }
            card("third", "The Debugger", "Step forwards, or backwards. Watch memory, look inside video memory, silence a channel, hide a background, patch code as it runs, and see which routine is eating the frame.", Art.code()) {
                Button("Look at Video Memory") { go { Windows.open(.console); Windows.open(.video) } }
                Button("Open the Debugger") { go { Windows.open(.console); Windows.open(.debugger) } }.style("third")
            }
        }.homogeneous()
        let explore = Box(.horizontal, spacing: 12) {
            tile("network-server-symbolic", "Let an AI drive", "Connect an agent with MCP") { Windows.open(.agentSetup) }
            tile("weather-windy-symbolic", "Glide over an island", "A new sum for every line") { go { play(1) } }
            tile("document-edit-symbolic", "Write something", "Open ARM source, and it runs") { go { play(2); Windows.open(.debugger) } }
            tile("starred-symbolic", "What’s new in \(WhatsNew.version)", "Everything in this version", new: WhatsNew.unseen) { Windows.open(.whatsNew) }
        }.homogeneous()
        let all = LaunchScreen.allCases
        let launch = DropDown(all.map(\.title), selected: all.firstIndex(of: LaunchScreen.preference) ?? 0) { AppSettings.store.set(all[$0].rawValue, forKey: LaunchScreen.key) }
        let footer = Box(.horizontal, spacing: 10) {
            Label("When \(App.name) opens, show", style: "dim-label")
            launch
            Spacer()
            Label("Menu ▸ Welcome to \(App.name) brings this back.", style: "dim-label")
        }
        let body = Box(.vertical, spacing: 24) { hero; cards; Label("Things to Try", style: "heading", "dim-label").xalign(0); explore; footer }.margin(top: 0, bottom: 22, start: 36, end: 36)
        let w = toolWindow("Welcome to \(App.name)", 1080, 960, header: HeaderBar(title: Label("")), ScrolledWindow(body, horizontal: GTK_POLICY_NEVER).expand())
        w.style("home")
        // (It's dark whatever the rest of the desktop is.)
        w.minimumSize(width: 900, height: 480)
        body.onDropFiles { u, _, _ in
            guard let f = u.first(where: Machine.canOpen) else { return false }
            go { m.open(f) }
            return true
        }
        // A cartridge chosen from here has gone in.
        let before = m.consoles
        w.track { if m.consoles != before { MainLoop.after(0) { w.close() } } }
        return w
    }

    private static func card(_ style: String, _ title: String, _ blurb: String, _ art: Widget, @WidgetList _ actions: () -> [Widget]) -> Widget {
        Box(.vertical, spacing: 12) {
            art.size(height: 132)
            Label(title, style: "title-2").xalign(0)
            Label(blurb, style: "dim-label").xalign(0).wrap().align(vertical: GTK_ALIGN_START).expand(vertical: true)
            Box(.vertical, spacing: 8, actions)
        }.style("home-card", style)
    }
    private static func tile(_ icon: String, _ title: String, _ detail: String, new: Bool = false, _ run: @escaping () -> Void) -> Widget {
        Button(child: Box(.horizontal, spacing: 12) {
            Icon(icon, size: 22)
            Box(.vertical, spacing: 2) { Label(title, style: "heading").xalign(0).ellipsize(); Label(detail, style: "caption", "dim-label").xalign(0).ellipsize() }.expand(horizontal: true)
            if new { Label("New", style: "new").align(vertical: GTK_ALIGN_CENTER) }
        }, run).style("explore")
    }
}

/// Something that moves, drawn so many times a second while it can be seen.
@MainActor
func moving(_ width: Int32, _ height: Int32, _ perSecond: Double, _ draw: @escaping @MainActor (Cairo, Double, Double, Double) -> Void) -> DrawingArea {
    let from = Date.now.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 3600), started = CACurrentMediaTime()
    let d = DrawingArea(width: width, height: height) { c, w, h in draw(c, w, h, from + CACurrentMediaTime() - started) }
    var last = 0.0
    d.onTick { _ in
        let t = CACurrentMediaTime()
        if t - last >= 1 / perSecond - 0.004 { last = t; d.queueDraw() }
        return true
    }
    return d.canTarget(false)
}

/// What there is to press: a cross, and two round ones on a slant.
@MainActor
enum LittleButtons {
    static func make(_ s: Double) -> Widget {
        DrawingArea(width: Int32((s * 6.05).rounded(.up)), height: Int32((s * 2).rounded(.up))) { c, _, h in
            let y = h / 2
            c.color(0.8, 0.8, 0.8)
            c.roundedRectangle(0, y - s * 0.32, s * 1.9, s * 0.64, radius: s * 0.18); c.fill()
            c.roundedRectangle(s * 0.63, y - s * 0.95, s * 0.64, s * 1.9, radius: s * 0.18); c.fill()
            c.color(0, 0, 0, 0.12); c.circle(s * 0.95, y, radius: s * 0.21); c.fill()
            for (i, l) in ["B", "A"].enumerated() {
                let r = s * 0.675, x = s * (3.675 + 1.7 * Double(i)), at = y + s * (i == 0 ? 0.28 : -0.28), font = "Sans Heavy \(Int(s * 0.7))px"
                c.circle(x, at, radius: r)
                c.shade((x, at - r), (x, at + r), [(Paint(0.62, 0.58, 1), 1), (Paint(0.33, 0.27, 0.78), 1)])
                c.color(1, 1, 1, 0.35); c.circle(x, at, radius: r - 0.5); c.stroke(width: 1)
                let m = c.measure(l, font: font)
                c.color(1, 1, 1, 0.9)
                c.text(l, x: x - m.width / 2, y: at - m.height / 2, font: font)
            }
        }.align(horizontal: GTK_ALIGN_CENTER).canTarget(false)
    }
}

/// See-through plastic, with what's behind it just showing.
@MainActor
enum Plastic {
    static func draw(_ c: Cairo, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ r: Double) {
        c.save()
        c.translate(x, y)
        c.roundedRectangle(0, 0, w, h, radius: r)
        c.color(0.2, 0.17, 0.46)
        c.fillPreserve()
        c.save()
        c.clip()
        // Tracks, always the same ones, with a pad at each end.
        var seed: UInt64 = 41
        func next() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 40) / Double(1 << 24) }
        for _ in 0..<34 {
            var p = (x: (next() * w / 8).rounded() * 8, y: (next() * h / 8).rounded() * 8)
            let from = p
            c.move(p.x, p.y)
            for _ in 0..<3 {
                let d = 14 + next() * 46, way = Int(next() * 8)
                p = (p.x + d * [1, 1, 0, -1, -1, -1, 0, 1][way], p.y + d * [0, 1, 1, 1, 0, -1, -1, -1][way])
                c.line(p.x, p.y)
            }
            c.color(0.55, 0.85, 0.75, 0.17)
            c.stroke(width: 1.6)
            c.color(0.95, 0.8, 0.5, 0.3)
            for e in [from, p] { c.circle(e.x, e.y, radius: 2.6); c.fill() }
        }
        c.restore()
        c.roundedRectangle(0, 0, w, h, radius: r)
        let light = cairo_pattern_create_linear(0, 0, w, h)
        for (at, v, a) in [(0.0, 1.0, 0.26), (0.5, 1, 0.03), (1, 0, 0.16)] { cairo_pattern_add_color_stop_rgba(light, at, v, v, v, a) }
        cairo_set_source(c.context, light)
        c.fill()
        cairo_pattern_destroy(light)
        c.roundedRectangle(0.6, 0.6, w - 1.2, h - 1.2, radius: r)
        let edge = cairo_pattern_create_linear(0, 0, 0, h)
        cairo_pattern_add_color_stop_rgba(edge, 0, 1, 1, 1, 0.55)
        cairo_pattern_add_color_stop_rgba(edge, 1, 1, 1, 1, 0.08)
        cairo_set_source(c.context, edge)
        c.stroke(width: 1.2)
        cairo_pattern_destroy(edge)
        c.restore()
    }
}

/// What the console was like: a small bright world, layer over layer, in see-through plastic.
@MainActor
enum LittleWorld {
    private static let across = 120, down = 72

    /// How high the land is, so far along, going round every `across` * 2.
    private static func height(_ x: Double, _ a: Double, _ b: Double, _ c: Double) -> Double {
        let t = x / Double(across * 2) * 2 * .pi
        return a * sin(t * 3 + c) + b * sin(t * 7 + c * 2) + b * 0.6 * sin(t * 13 + c * 3)
    }

    static func make() -> Widget {
        moving(420, 260, 30) { c, w, h, t in
            Plastic.draw(c, 0, 0, w, h, 34)
            c.paint(Paint(0.05, 0.045, 0.11)); c.roundedRectangle(26, 13, w - 52, h - 26, radius: 11); c.fill()
            c.save()
            c.translate(39, 26)
            let px = (w - 78) / Double(across)
            c.roundedRectangle(0, 0, w - 78, min(h - 52, px * Double(down)), radius: 5)
            c.clip()
            world(c, px, t)
            c.restore()
        }.accessibleLabel("A paper glider crossing some hills in the evening, on a small screen in see-through plastic")
    }

    private static func world(_ g: Cairo, _ px: Double, _ t: Double) {
        func box(_ x: Int, _ y: Int, _ w: Int, _ h: Int, _ c: Paint, _ a: Double = 1) { g.paint(c, a); g.rectangle(Double(x) * px, Double(y) * px, Double(w) * px + 0.4, Double(h) * px + 0.4); g.fill() }
        let white = Paint(1, 1, 1)
        // An evening sky, a line or two to a colour.
        for y in stride(from: 0, to: down, by: 2) {
            let f = Double(y) / Double(down)
            box(0, y, across, 2, Paint(min(1, 0.16 + f * 0.95), 0.14 + f * 0.55, 0.48 + f * 0.24))
        }
        for i in 0..<18 where i % 5 != Int(t * 1.5) % 5 { box((i * 37 + 11) % across, (i * 23 + 3) % 24, 1, 1, white, 0.75) }
        for y in 0..<17 { let w = Int((72.0 - (Double(y) - 8) * (Double(y) - 8)).squareRoot().rounded()); if y < 9 || y % 3 != 0 { box(84 - w, 24 + y, w * 2, 1, Paint(1, 0.86 - Double(y) * 0.018, 0.56)) } }
        // Hills, each going by at its own speed.
        let layers: [(Double, Double, Double, Double, Double, Paint, Paint)] = [
            (3, 46, 5, 2.2, 0.4, Paint(0.47, 0.33, 0.68), Paint(0.56, 0.40, 0.74)),
            (8, 53, 4, 2, 1.7, Paint(0.27, 0.25, 0.60), Paint(0.36, 0.36, 0.72)),
            (18, 61, 2.5, 1.5, 3.1, Paint(0.10, 0.36, 0.44), Paint(0.28, 0.72, 0.58)),
        ]
        for (n, l) in layers.enumerated() {
            let (speed, base, a, b, k, dark, light) = l, from = Int(t * speed)
            for x in 0..<across {
                let at = x + from, y = Int((base - height(Double(at), a, b, k)).rounded())
                box(x, y, 1, down - y, dark)
                box(x, y, 1, n == 2 ? 2 : 1, light)
                if n == 2, at % 19 == 0 { box(x, y - 5, 1, 5, Paint(0.2, 0.2, 0.3)); box(x - 2, y - 8, 5, 4, Paint(0.16, 0.52, 0.44)); box(x - 1, y - 9, 3, 1, light) }
            }
        }
        // Glass bubbles, that show what's behind them.
        for i in 0..<5 {
            let d = Double(i), r = 4 + i % 3 * 2
            let x = Int((d * 31 + 140 - t * (5 + d)).truncatingRemainder(dividingBy: 150)), y = Int(20 + d * 6 + 4 * sin(t * 0.9 + d * 1.7)), bx = x < -12 ? x + 150 : x
            g.circle(Double(bx) * px, Double(y) * px, radius: Double(r) * px)
            g.paint(white, 0.2); g.fillPreserve()
            g.paint(white, 0.55); g.stroke(width: px * 0.7)
            box(bx - r / 2, y - r / 2, 2, 1, white, 0.9)
        }
        // A paper glider.
        let gx = 34 + Int((3 * sin(t * 0.7)).rounded()), gy = 34 + Int((4 * sin(t * 1.1)).rounded())
        for (x, y, w, c) in [(0, 0, 4, white), (1, 1, 8, white), (3, 2, 10, Paint(0.93, 0.93, 0.93)), (5, 3, 7, Paint(0.76, 0.76, 0.92)), (4, 4, 4, Paint(0.58, 0.58, 0.82))] { box(gx + x, gy + y, w, 1, c) }
        // The gaps between its dots.
        g.color(0, 0, 0, 0.16)
        for y in 0...down { g.rectangle(0, Double(y) * px, Double(across) * px, 0.6) }
        for x in 0...across { g.rectangle(Double(x) * px, 0, 0.6, Double(down) * px) }
        g.fill()
    }
}

@MainActor
private enum Art {
    private static func back(_ c: Cairo, _ w: Double, _ h: Double, _ a: Paint, _ b: Paint) {
        c.roundedRectangle(0, 0, w, h, radius: 12)
        c.clip()
        c.rectangle(0, 0, w, h)
        c.shade((0, 0), (w, h), [(a, 0.42), (b, 0.08)])
    }
    /// A cartridge, going in.
    static func cartridge() -> Widget {
        moving(200, 132, 30) { c, w, h, t in
            back(c, w, h, Look.indigo, Look.cyan)
            // Small, wide, and with a lip along the top.
            let x = w / 2 - 77, y = h - 104 + 5 * sin(t * 1.3)
            Plastic.draw(c, x, y, 154, 96, 9)
            c.color(0, 0, 0, 0.2); c.rectangle(x, y + 13, 154, 2); c.fill()
            c.save()
            c.translate(x + 19, y + 22)
            c.roundedRectangle(0, 0, 116, 56, radius: 5)
            c.clip()
            c.rectangle(0, 0, 116, 56)
            c.shade((116, 0), (0, 56), [(Paint(hue: 0.53, saturation: 0.55, brightness: 0.95), 1), (Paint(hue: 0.69, saturation: 0.72, brightness: 0.55), 1)])
            for i in 0..<2 {
                c.move(0, 56)
                for n in stride(from: 0.0, through: 116, by: 2) { c.line(n, 56 * (0.55 + 0.2 * Double(i)) - 7 * sin(n / (13 + 6 * Double(i)) + Double(i) * 2)) }
                c.line(116, 56)
                c.color(1, 1, 1, i == 0 ? 0.18 : 0.28)
                c.fill()
            }
            c.restore()
            c.color(0.16, 0.14, 0.34); c.rectangle(0, h - 24, w, 24); c.fill()
            c.color(0, 0, 0, 0.7); c.rectangle(w / 2 - 84, h - 24, 168, 5); c.fill()
        }
    }
    /// Some covers, fanned out: the user's own, or the Classics'.
    static func covers() -> Widget {
        let l = GameLibrary.shared, mine = l.games.filter { l.cover($0) != nil }.prefix(5)
        let all: [Cover.What] = mine.count >= 5 ? mine.map { .of($0) } : [5, 2, 0, 1, 12].map { .of(Classic.all[$0]) }
        return DrawingArea(width: 200, height: 132) { c, w, h in
            back(c, w, h, Look.cyan, Look.indigo)
            for i in [0, 4, 1, 3, 2] {
                let place = Double(i) - 2
                c.save()
                c.translate(w / 2 + place * 42, h / 2 + 48 + abs(place) * 7)
                cairo_rotate(c.context, place * 9 * .pi / 180)
                c.translate(-42, -84)
                c.color(0, 0, 0, 0.35); c.roundedRectangle(-2, 0, 88, 88, radius: 7); c.fill()
                c.roundedRectangle(0, 0, 84, 84, radius: 5)
                c.clip()
                Cover.draw(c, all[i], 84, 84)
                c.restore()
            }
        }.canTarget(false)
    }
    /// Code scrolling past a breakpoint.
    private static let lines = ["ldr    r4, =player", "ldrh   r0, [r4]", "ldrh   r1, [r4, #2]", "add    r0, r1", "strh   r0, [r4]", "bl     draw_sprites", "ldr    r2, =REG_BG0HOFS", "lsr    r0, #8", "strh   r0, [r2]", "swi    VBlankIntrWait", "b      loop"]
    static func code() -> Widget {
        moving(200, 132, 4) { c, w, h, t in
            back(c, w, h, Look.mint, Look.indigo)
            for row in 0..<7 {
                let i = (Int(t / 0.8) + row) % lines.count, y = h / 2 + (Double(row) - 3.5) * 18, font = "Monospace 12px"
                if row == 3 { c.paint(Look.mint); c.rectangle(0, y, w, 18); c.fill() }
                if i == 5 { c.color(1, 0.25, 0.25); c.circle(16, y + 9, radius: 4); c.fill() }
                c.color(1, 1, 1, 0.35); c.text(String(format: "%08X", 0x0800_1A40 + i * 2), x: 28, y: y + 1, font: font)
                if row == 3 { c.color(0, 0, 0) } else { c.color(1, 1, 1, 0.85) }
                c.text(lines[i], x: 100, y: y + 1, font: font)
            }
        }
    }
}
