import SwiftUI

/// The first thing MacGba shows (unless Settings says otherwise): its
/// three parts, the console, the Game Library and the debugger, and things
/// worth trying. (After MacBeeb's and MacArch's.)
struct WelcomeScreen: View {
    static let title = "Welcome to MacGba"
    @AppStorage(LaunchScreen.key, store: AppSettings.store) private var launch = LaunchScreen.preference
    @State private var library = GameLibrary.shared
    @State private var unseen = WhatsNew.unseen

    var body: some View {
        VStack(alignment: .leading, spacing: 26) {
            hero
            HStack(alignment: .top, spacing: 18) { consoleCard; gamesCard; debugCard }
                .fixedSize(horizontal: false, vertical: true)
            explore
            footer
        }
        .padding(.horizontal, 36).padding(.top, 30).padding(.bottom, 22)
        .frame(width: 1060)
        .background(HomeBackground())
        .preferredColorScheme(.dark)
        .dropDestination(for: URL.self) { urls, _ in
            guard let u = urls.first(where: Machine.canOpen) else { return false }
            go { Machine.shared.open(u) }
            return true
        }
    }

    private func go(_ action: () -> Void) {
        action()
        Windows.dismiss?(id: Windows.ID.welcome.rawValue)
    }

    // MARK: Hero

    private var hero: some View {
        HStack(alignment: .center, spacing: 32) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Welcome to").font(.title2.weight(.medium)).foregroundStyle(.secondary)
                Text("MacGba")
                    .font(.system(size: 64, weight: .heavy, design: .rounded))
                    .foregroundStyle(LinearGradient(colors: [.white, Color(white: 0.78)], startPoint: .top, endPoint: .bottom))
                Text("The Game Boy Advance, on your Mac’s bigger screen. Put a cartridge in and play, look through your library, or take the whole machine apart while it runs.")
                    .font(.title3).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: 470, alignment: .leading)
                LittleButtons().padding(.top, 4)
            }
            Spacer(minLength: 0)
            LittleWorld().frame(width: 420, height: 252)
        }
    }

    // MARK: The three parts

    private var consoleCard: some View {
        WelcomeCard(colour: .indigo, symbol: "gamecontroller", title: "The Console",
                    blurb: "Everything saves as it should, even the clock in the cartridge. Plug in a controller, or play from the keyboard, and rewind when it goes wrong.") {
            CartridgeArt()
        } actions: {
            if let g = library.recent.first {
                Button { go { Machine.shared.open(g.url, resume: Machine.shared.hasResume(g.url)) } } label: {
                    Label("Continue \(g.title)", systemImage: "play.fill").lineLimit(1).frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered).controlSize(.large)
                .help("Pick up where you left off")
            }
            Button { if let u = Included.all[0].url { go { Machine.shared.open(u) } } } label: { Label("Try a Demo", systemImage: "sparkles.tv").frame(maxWidth: .infinity) }
                .buttonStyle(.bordered).controlSize(.large)
                .help("One of the programs that come with MacGba")
            Button { let m = Machine.shared; m.openCartridge(); if m.isOn { go {} } } label: { Label("Open a Cartridge…", systemImage: "square.and.arrow.down").frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent).tint(.indigo).controlSize(.large)
                .help("A ROM: GBA, AGB, BIN, MB or ELF, zipped or not. Or ARM source")
        }
    }

    private var gamesCard: some View {
        WelcomeCard(colour: .cyan, symbol: "books.vertical", title: "Game Library",
                    blurb: "Drag in your ROMs, or a whole folder of them, and they’re sorted, named and ready. With the GBA Classics, a Top 25 to look out on your shelves.") {
            CoverFan()
        } actions: {
            Button { go { Windows.open(.library) } } label: { Label("Browse Games", systemImage: "gamecontroller").frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent).tint(.cyan).controlSize(.large)
        }
    }

    private var debugCard: some View {
        WelcomeCard(colour: .mint, symbol: "ladybug", title: "The Debugger",
                    blurb: "Step forwards, or backwards. Watch memory, look inside video memory, silence a channel, hide a background, patch code as it runs, and see which routine is eating the frame.") {
            CodeArt()
        } actions: {
            Button { go { Windows.open(.console); Windows.open(.video) } } label: { Label("Look at Video Memory", systemImage: "square.grid.3x3.square").frame(maxWidth: .infinity) }
                .buttonStyle(.bordered).controlSize(.large)
            Button { go { Windows.open(.console); Windows.open(.debugger) } } label: { Label("Open the Debugger", systemImage: "hammer").frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent).tint(.mint).controlSize(.large)
        }
    }

    // MARK: Explore

    private var explore: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Things to Try").font(.headline).foregroundStyle(.secondary)
            HStack(spacing: 12) {
                ExploreTile(symbol: "brain", colour: .indigo, title: "Let an AI drive", detail: "Connect an agent with MCP") { Windows.open(.agentSetup) }
                ExploreTile(symbol: "wind", colour: .cyan, title: "Glide over an island", detail: "A new sum for every line") { if let u = Included.all[1].url { go { Machine.shared.open(u) } } }
                ExploreTile(symbol: "hammer", colour: .orange, title: "Write something", detail: "Open ARM source, and it runs") {
                    if let u = Included.all[2].url { go { Machine.shared.open(u); Windows.open(.debugger) } }
                }
                ExploreTile(symbol: "gift", colour: .blue, title: "What’s new in \(WhatsNew.version)", detail: "Everything in this version", badge: unseen ? "New" : nil) {
                    unseen = false
                    Windows.open(.whatsNew)
                }
            }
        }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            Text("When MacGba opens, show").foregroundStyle(.secondary)
            Picker("When MacGba opens, show", selection: $launch) { ForEach(LaunchScreen.allCases) { Text($0.title).tag($0) } }.labelsHidden().fixedSize()
            Spacer()
            Text("Window ▸ Welcome to MacGba brings this back.").font(.callout).foregroundStyle(.tertiary)
        }
    }
}

// MARK: - Pieces

private struct WelcomeCard<Art: View, Actions: View>: View {
    let colour: Color
    let symbol: String
    var fallback: String?
    let title: String
    let blurb: String
    @ViewBuilder var art: Art
    @ViewBuilder var actions: Actions
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            art.frame(height: 132).frame(maxWidth: .infinity).clipShape(RoundedRectangle(cornerRadius: 12))
            HStack(spacing: 8) {
                Image(systemName: NSImage(systemSymbolName: symbol, accessibilityDescription: nil) == nil ? fallback ?? "square" : symbol).foregroundStyle(colour)
                Text(title).font(.title2.weight(.bold))
            }
            Text(blurb).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            VStack(spacing: 8) { actions }
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background { RoundedRectangle(cornerRadius: 18).fill(.white.opacity(hovering ? 0.085 : 0.055)) }
        .overlay {
            RoundedRectangle(cornerRadius: 18)
                .strokeBorder(LinearGradient(colors: [colour.opacity(hovering ? 0.9 : 0.45), .white.opacity(0.06)], startPoint: .top, endPoint: .bottom), lineWidth: 1.5)
        }
        .shadow(color: colour.opacity(hovering ? 0.35 : 0), radius: 22)
        .scaleEffect(hovering ? 1.012 : 1)
        .animation(.snappy(duration: 0.2), value: hovering)
        .onHover { hovering = $0 }
    }
}

private struct ExploreTile: View {
    let symbol: String, colour: Color, title: String, detail: String
    var badge: String?
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: symbol).font(.title2).foregroundStyle(colour).frame(width: 30)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.callout.weight(.semibold)).lineLimit(1)
                    Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let badge { Text(badge).font(.caption.weight(.bold)).padding(.horizontal, 7).padding(.vertical, 3).background(colour, in: Capsule()) }
            }
            .padding(12)
            .frame(maxWidth: .infinity)
            .background(.white.opacity(hovering ? 0.09 : 0.05), in: RoundedRectangle(cornerRadius: 12))
            .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(colour.opacity(hovering ? 0.7 : 0), lineWidth: 1.5) }
            .contentShape(RoundedRectangle(cornerRadius: 12))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}

private struct HomeBackground: View {
    var body: some View {
        ZStack {
            Color(red: 0.045, green: 0.045, blue: 0.095)
            RadialGradient(colors: [Color.indigo.opacity(0.42), .clear], center: UnitPoint(x: 0.05, y: 0), startRadius: 0, endRadius: 520)
            RadialGradient(colors: [Color.cyan.opacity(0.12), .clear], center: UnitPoint(x: 1, y: 0.15), startRadius: 0, endRadius: 560)
            RadialGradient(colors: [Color.mint.opacity(0.07), .clear], center: UnitPoint(x: 0.5, y: 1.1), startRadius: 0, endRadius: 600)
        }
        .ignoresSafeArea()
    }
}

/// What there is to press: a cross, and two round ones on a slant.
struct LittleButtons: View {
    var size = 20.0
    var body: some View {
        HStack(alignment: .center, spacing: size * 1.1) {
            ZStack {
                ForEach([0.0, 90], id: \.self) { a in
                    RoundedRectangle(cornerRadius: size * 0.18).fill(Color(white: 0.8)).frame(width: size * 1.9, height: size * 0.64).rotationEffect(.degrees(a))
                }
                Circle().fill(.black.opacity(0.12)).frame(width: size * 0.42)
            }.frame(width: size * 1.9, height: size * 1.9)
            HStack(spacing: size * 0.35) { button("B").offset(y: size * 0.28); button("A").offset(y: -size * 0.28) }
        }
        .accessibilityHidden(true)
    }
    private func button(_ l: String) -> some View {
        Circle().fill(LinearGradient(colors: [Color(red: 0.62, green: 0.58, blue: 1), Color(red: 0.33, green: 0.27, blue: 0.78)], startPoint: .top, endPoint: .bottom))
            .overlay { Circle().strokeBorder(.white.opacity(0.35), lineWidth: 1) }
            .overlay { Text(l).font(.system(size: size * 0.7, weight: .heavy, design: .rounded)).foregroundStyle(.white.opacity(0.9)) }
            .frame(width: size * 1.35, height: size * 1.35)
    }
}

/// See-through plastic, with what's behind it just showing.
private struct Plastic: View {
    var radius = 20.0
    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: radius).fill(Color(red: 0.2, green: 0.17, blue: 0.46))
            Canvas { g, size in
                // Tracks, always the same ones, with a pad at each end; and a few chips.
                var seed: UInt64 = 41
                func next() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 40) / Double(1 << 24) }
                for _ in 0..<34 {
                    var p = CGPoint(x: (next() * size.width / 8).rounded() * 8, y: (next() * size.height / 8).rounded() * 8)
                    let from = p
                    let line = Path { l in
                        l.move(to: p)
                        for _ in 0..<3 {
                            let d = 14 + next() * 46, way = Int(next() * 8)
                            p = CGPoint(x: p.x + d * [1, 1, 0, -1, -1, -1, 0, 1][way], y: p.y + d * [0, 1, 1, 1, 0, -1, -1, -1][way])
                            l.addLine(to: p)
                        }
                    }
                    g.stroke(line, with: .color(Color(red: 0.55, green: 0.85, blue: 0.75).opacity(0.17)), lineWidth: 1.6)
                    for e in [from, p] { g.fill(Path(ellipseIn: CGRect(x: e.x - 2.6, y: e.y - 2.6, width: 5.2, height: 5.2)), with: .color(Color(red: 0.95, green: 0.8, blue: 0.5).opacity(0.3))) }
                }
            }.clipShape(RoundedRectangle(cornerRadius: radius)).blur(radius: 0.6)
            RoundedRectangle(cornerRadius: radius).fill(LinearGradient(colors: [.white.opacity(0.26), .white.opacity(0.03), .black.opacity(0.16)], startPoint: .topLeading, endPoint: .bottomTrailing))
            RoundedRectangle(cornerRadius: radius).strokeBorder(LinearGradient(colors: [.white.opacity(0.55), .white.opacity(0.08)], startPoint: .top, endPoint: .bottom), lineWidth: 1.2)
        }
    }
}

/// A cartridge, going in.
private struct CartridgeArt: View {
    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30)) { c in
            let t = c.date.timeIntervalSinceReferenceDate
            ZStack(alignment: .bottom) {
                LinearGradient(colors: [Color.indigo.opacity(0.5), Color.cyan.opacity(0.06)], startPoint: .topLeading, endPoint: .bottomTrailing)
                // Small, wide, and with a lip along the top.
                ZStack(alignment: .top) {
                    Plastic(radius: 9)
                    Rectangle().fill(.black.opacity(0.2)).frame(height: 2).padding(.top, 13)
                    RoundedRectangle(cornerRadius: 5)
                        .fill(LinearGradient(colors: [Color(hue: 0.53, saturation: 0.55, brightness: 0.95), Color(hue: 0.69, saturation: 0.72, brightness: 0.55)], startPoint: .topTrailing, endPoint: .bottomLeading))
                        .overlay(alignment: .bottom) { Hills().clipShape(RoundedRectangle(cornerRadius: 5)) }
                        .frame(width: 116, height: 56).padding(.top, 22)
                }
                .frame(width: 154, height: 96)
                .shadow(color: .black.opacity(0.5), radius: 10, y: 4)
                .offset(y: -8 + 5 * sin(t * 1.3))
                Rectangle().fill(Color(red: 0.16, green: 0.14, blue: 0.34)).frame(height: 24).overlay(alignment: .top) { Rectangle().fill(.black.opacity(0.7)).frame(width: 168, height: 5) }
            }
        }
        .accessibilityHidden(true)
    }
}

private struct Hills: View {
    var body: some View {
        Canvas { g, size in
            for (i, c) in [Color.white.opacity(0.18), Color.white.opacity(0.28)].enumerated() {
                g.fill(Path { p in
                    p.move(to: CGPoint(x: 0, y: size.height))
                    for x in stride(from: 0, through: size.width, by: 2) { p.addLine(to: CGPoint(x: x, y: size.height * (0.55 + 0.2 * Double(i)) - 7 * sin(x / (13 + 6 * Double(i)) + Double(i) * 2))) }
                    p.addLine(to: CGPoint(x: size.width, y: size.height))
                }, with: .color(c))
            }
        }
    }
}

/// Some covers, fanned out: the user's own, or the Classics'.
private struct CoverFan: View {
    @State private var library = GameLibrary.shared
    var body: some View {
        ZStack {
            LinearGradient(colors: [Color.cyan.opacity(0.3), Color.indigo.opacity(0.08)], startPoint: .topLeading, endPoint: .bottomTrailing)
            let mine = library.games.filter { library.cover($0) != nil }.prefix(5)
            ForEach(0..<5) { i in
                let place = Double(i) - 2
                Group {
                    if mine.count >= 5 { CoverView(game: mine[i]) } else { DrawnCover(classic: Classic.all[[5, 2, 0, 1, 12][i]]) }
                }
                .frame(width: 84, height: 84)
                .clipShape(RoundedRectangle(cornerRadius: 5))
                .shadow(color: .black.opacity(0.5), radius: 6, y: 3)
                .rotationEffect(.degrees(place * 9), anchor: .bottom)
                .offset(x: place * 42, y: abs(place) * 7 + 6)
                .zIndex(-abs(place))
            }
        }
        .accessibilityHidden(true)
    }
}

/// Code scrolling past a breakpoint.
private struct CodeArt: View {
    static let code = ["ldr    r4, =player", "ldrh   r0, [r4]", "ldrh   r1, [r4, #2]", "add    r0, r1", "strh   r0, [r4]", "bl     draw_sprites", "ldr    r2, =REG_BG0HOFS", "lsr    r0, #8", "strh   r0, [r2]", "swi    VBlankIntrWait", "b      loop"]
    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.8)) { c in
            let n = Int(c.date.timeIntervalSinceReferenceDate / 0.8)
            ZStack(alignment: .leading) {
                LinearGradient(colors: [Color.mint.opacity(0.28), Color.indigo.opacity(0.08)], startPoint: .topLeading, endPoint: .bottomTrailing)
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(0..<7) { row in
                        let i = (n + row) % Self.code.count
                        HStack(spacing: 8) {
                            Circle().fill(i == 5 ? Color.red : .clear).frame(width: 8, height: 8)
                            Text(String(format: "%08X", 0x0800_1A40 + i * 2)).foregroundStyle(.white.opacity(0.35))
                            Text(Self.code[i]).foregroundStyle(row == 3 ? Color.black : .white.opacity(0.85))
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 12)
                        .background(row == 3 ? Color.mint : .clear)
                    }
                }
                .font(.system(size: 11.5, weight: .medium, design: .monospaced))
            }
        }
        .accessibilityHidden(true)
    }
}

/// What the console was like: a small bright world, layer over layer, in see-through plastic.
struct LittleWorld: View {
    private static let across = 120, down = 72

    /// How high the land is, so far along, going round every `across` * 2.
    private static func height(_ x: Double, _ a: Double, _ b: Double, _ c: Double) -> Double {
        let t = x / Double(across * 2) * 2 * .pi
        return a * sin(t * 3 + c) + b * sin(t * 7 + c * 2) + b * 0.6 * sin(t * 13 + c * 3)
    }

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30)) { c in
            let t = c.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 3600)
            Canvas { g, size in
                let px = size.width / Double(Self.across)
                func box(_ x: Int, _ y: Int, _ w: Int, _ h: Int, _ c: Color) { g.fill(Path(CGRect(x: Double(x) * px, y: Double(y) * px, width: Double(w) * px + 0.4, height: Double(h) * px + 0.4)), with: .color(c)) }
                // An evening sky, a line or two to a colour.
                for y in stride(from: 0, to: Self.down, by: 2) {
                    let f = Double(y) / Double(Self.down)
                    box(0, y, Self.across, 2, Color(red: 0.16 + f * 0.95, green: 0.14 + f * 0.55, blue: 0.48 + f * 0.24))
                }
                for i in 0..<18 where i % 5 != Int(t * 1.5) % 5 { box((i * 37 + 11) % Self.across, (i * 23 + 3) % 24, 1, 1, .white.opacity(0.75)) }
                for y in 0..<17 { let w = Int((72.0 - (Double(y) - 8) * (Double(y) - 8)).squareRoot().rounded()); if y < 9 || y % 3 != 0 { box(84 - w, 24 + y, w * 2, 1, Color(red: 1, green: 0.86 - Double(y) * 0.018, blue: 0.56)) } }
                // Hills, each going by at its own speed.
                let layers: [(Double, Double, Double, Double, Double, Color, Color)] = [
                    (3, 46, 5, 2.2, 0.4, Color(red: 0.47, green: 0.33, blue: 0.68), Color(red: 0.56, green: 0.40, blue: 0.74)),
                    (8, 53, 4, 2, 1.7, Color(red: 0.27, green: 0.25, blue: 0.60), Color(red: 0.36, green: 0.36, blue: 0.72)),
                    (18, 61, 2.5, 1.5, 3.1, Color(red: 0.10, green: 0.36, blue: 0.44), Color(red: 0.28, green: 0.72, blue: 0.58)),
                ]
                for (n, l) in layers.enumerated() {
                    let (speed, base, a, b, k, dark, light) = l, from = Int(t * speed)
                    for x in 0..<Self.across {
                        let at = x + from, y = Int((base - Self.height(Double(at), a, b, k)).rounded())
                        box(x, y, 1, Self.down - y, dark)
                        box(x, y, 1, n == 2 ? 2 : 1, light)
                        if n == 2, at % 19 == 0 { box(x, y - 5, 1, 5, Color(red: 0.2, green: 0.2, blue: 0.3)); box(x - 2, y - 8, 5, 4, Color(red: 0.16, green: 0.52, blue: 0.44)); box(x - 1, y - 9, 3, 1, light) }
                    }
                }
                // Glass bubbles, that show what's behind them.
                for i in 0..<5 {
                    let d = Double(i), r = 4 + i % 3 * 2
                    let x = Int((d * 31 + 140 - t * (5 + d)).truncatingRemainder(dividingBy: 150)), y = Int(20 + d * 6 + 4 * sin(t * 0.9 + d * 1.7)), bx = x < -12 ? x + 150 : x
                    let circle = Path(ellipseIn: CGRect(x: Double(bx - r) * px, y: Double(y - r) * px, width: Double(r * 2) * px, height: Double(r * 2) * px))
                    g.fill(circle, with: .color(.white.opacity(0.2)))
                    g.stroke(circle, with: .color(.white.opacity(0.55)), lineWidth: px * 0.7)
                    box(bx - r / 2, y - r / 2, 2, 1, .white.opacity(0.9))
                }
                // A paper glider.
                let gx = 34 + Int((3 * sin(t * 0.7)).rounded()), gy = 34 + Int((4 * sin(t * 1.1)).rounded())
                for (x, y, w, c) in [(0, 0, 4, Color.white), (1, 1, 8, .white), (3, 2, 10, Color(white: 0.93)), (5, 3, 7, Color(red: 0.76, green: 0.76, blue: 0.92)), (4, 4, 4, Color(red: 0.58, green: 0.58, blue: 0.82))] { box(gx + x, gy + y, w, 1, c) }
                // The gaps between its dots.
                for y in 0...Self.down { g.fill(Path(CGRect(x: 0, y: Double(y) * px, width: size.width, height: 0.6)), with: .color(.black.opacity(0.16))) }
                for x in 0...Self.across { g.fill(Path(CGRect(x: Double(x) * px, y: 0, width: 0.6, height: size.height)), with: .color(.black.opacity(0.16))) }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 5))
        .padding(13)
        .background(RoundedRectangle(cornerRadius: 11).fill(Color(red: 0.05, green: 0.045, blue: 0.11)))
        .padding(.horizontal, 26).padding(.vertical, 13)
        .background(Plastic(radius: 34).shadow(color: .black.opacity(0.6), radius: 18, y: 8))
        .shadow(color: .indigo.opacity(0.45), radius: 34)
        .accessibilityElement()
        .accessibilityLabel("A paper glider crossing some hills in the evening, on a small screen in see-through plastic")
    }
}

/// What MacGba shows when it opens.
enum LaunchScreen: String, CaseIterable, Identifiable {
    case welcome, console, library
    var id: String { rawValue }
    static let key = "launchScreen"
    var title: String {
        switch self {
        case .welcome: "The Welcome Screen"
        case .console: "The Console"
        case .library: "The Game Library"
        }
    }
    static var preference: LaunchScreen { AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome }
    nonisolated static let atLaunch: LaunchScreen = AppSettings.store.string(forKey: key).flatMap(LaunchScreen.init) ?? .welcome
}

/// With the welcome screen as the opening screen, MacGba's a place to
/// come back to: closing the last other window brings it back, and closing
/// that quits.
@MainActor
enum WelcomeReturn {
    static func start() {
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { note in
            let title = (note.object as? NSWindow)?.title
            MainActor.assumeIsolated {
                guard LaunchScreen.preference == .welcome, !AppSettings.isSelfTest else { return }
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(400))
                    guard !NSApp.windows.contains(where: { $0.isVisible && !($0 is NSPanel) && $0.styleMask.contains(.titled) }) else { return }
                    if title == WelcomeScreen.title { NSApp.terminate(nil) } else { Windows.open(.welcome) }
                }
            }
        }
    }
}
