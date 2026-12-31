import GbaKit
import CGtk
import Foundation

/// With MACGBA_SELFTEST set to a folder, the app goes through its own
/// windows with the programs that come with it, saves a picture of each
/// there, writes results.txt, and quits. Its settings and files are its own.
@MainActor
enum SelfTest {
    private static var lines: [String] = []
    private static var folder: URL { AppSettings.selfTestFolder! }

    private static func check(_ what: String, _ ok: Bool, _ detail: String = "") {
        lines.append("\(ok ? "pass" : "FAIL")  \(what)\(detail.isEmpty ? "" : "  (\(detail))")")
        try? lines.joined(separator: "\n").write(to: folder.appendingPathComponent("results.txt"), atomically: true, encoding: .utf8)
    }
    private static func wait(_ s: Double) async { try? await Task.sleep(for: .seconds(s)) }
    private static func until(_ s: Double, _ f: () -> Bool) async -> Bool {
        let end = Date().addingTimeInterval(s)
        while Date() < end { if f() { return true }; await wait(0.05) }
        return f()
    }
    private static func shoot(_ id: Windows.ID, as name: String? = nil) async {
        guard let w = Windows.existing(id) else { return check("window \(id.rawValue)", false) }
        await shoot(w, as: name ?? id.rawValue)
    }
    private static func shoot(_ w: Widget, as name: String) async {
        let u = folder.appendingPathComponent("\(name).png")
        await Capture.writeAfterPaint(w, to: u.path)
        let size = (try? FileManager.default.attributesOfItem(atPath: u.path)[.size] as? Int) ?? 0
        check("window \(name)", size > 2000, "\(w.width)x\(w.height), \(size) bytes")
    }

    static func start() {
        // (Its windows may well be behind somebody's.)
        let activity = ProcessInfo.processInfo.beginActivity(options: .userInitiated, reason: "Testing")
        Task {
            await run()
            Updates.test { check($0, $1) }
            ProcessInfo.processInfo.endActivity(activity)
            check("finished", true)
            Application.shared.quit()
        }
    }

    private static func run() async {
        await wait(1.5)
        let m = Machine.shared
        check("opens", Windows.existing(.welcome)?.isVisible == true)
        await shoot(.welcome)
        guard let hello = Included.all[0].url, let glide = Included.all[1].url, let burrow = Included.all[2].url else { return check("the programs that come with it", false) }
        Windows.open(.console)
        await wait(1)
        check("nothing's in it", !m.isOn)
        await shoot(.console, as: "console-empty")

        m.open(hello)
        check("no error opening", m.error == nil, m.error ?? "")
        check("switched on", m.isOn)
        guard let h = m.host else { return }
        check("runs", await until(5) { Double(h.published.now) > h.hz })
        await wait(3)
        check("at the right speed", abs(h.published.speed - 1) < 0.05, "\(h.published.speed)")
        m.toggleSpeed()
        await wait(2)
        check("full speed is faster", h.published.speed > 2, "\(h.published.speed)")
        m.toggleSpeed()
        check("a picture", Set(h.published.picture.pixels).count > 8, "\(Set(h.published.picture.pixels).count) colours")
        check("and it's what's in the window", Set(shown()).count > 8)
        if let i = m.renderer?.image(width: 1440, height: 960), let png = i.png { try? png.write(to: folder.appendingPathComponent("screen.png")) }
        AppSettings.shared.screenColours = true
        if let i = m.renderer?.image(width: 1440, height: 960), let png = i.png { try? png.write(to: folder.appendingPathComponent("screen-colours.png")) }
        AppSettings.shared.screenColours = false
        await shoot(.console)

        // Input reaches it.
        let pad = { () async -> [String] in ((try? await h.answer { ($0.object("hardware")["pad"] as? JSON)?["buttons"] as? [String] }) ?? nil) ?? [] }
        _ = InputCenter.shared.key(7, down: true)
        await wait(0.2)
        let held = await pad()
        check("a key is a button", held.map { $0.lowercased() } == ["a"], held.joined(separator: ","))
        InputCenter.shared.releaseKeys()

        m.pause()
        await wait(0.1)
        let at = h.published.now
        await wait(0.3)
        check("pauses", h.published.now == at)
        m.quickSave()
        check("saves a state", FileManager.default.fileExists(atPath: m.quickURL(1).path), m.error ?? "")
        m.resume()
        await wait(1)
        m.pause()
        m.quickLoad()
        await wait(0.2)
        check("loads a state", h.published.now == at, "\(h.published.now) and \(at)")
        m.resume()
        await wait(2)
        let before = h.published.now
        m.rewind(1)
        await wait(0.1)
        check("rewinds", h.published.now < before)
        m.showingTimeline = true
        await wait(1)
        check("the timeline holds it still", m.paused)
        m.showingTimeline = false
        m.resume()

        m.toggleRecording()
        await wait(1.5)
        let movie = m.recording
        m.toggleRecording()
        await wait(1.5)
        let size = movie.flatMap { try? FileManager.default.attributesOfItem(atPath: $0.path)[.size] as? Int } ?? 0
        check("records a movie", size > 10_000, "\(size) bytes")
        m.screenshot()
        check("no error so far", m.error == nil, m.error ?? "")

        await debugger()

        // The windows that look inside go on to the next cartridge too.
        // (Bigger than they are, as a desktop doesn't have a window draw while it's wholly covered.)
        Windows.existing(.console)?.setDefaultSize(width: 1280, height: 900)
        await wait(0.5)
        for w in [Windows.ID.video, .chips, .debugger] { Windows.open(w) }
        let video = { Windows.existing(.video)?.title ?? "no window" }
        var stuck = "", waiting = "", drawing = "", debugging = ""
        for i in 1...10 {
            let (u, mode) = i % 2 == 1 ? (glide, "Mode 1") : (hello, "Mode 0"), old = m.host
            m.open(u)
            // The last one doesn't leave anybody waiting.
            var refused = false
            Task { do { _ = try await old?.answer { $0.now } } catch { refused = true } }
            if !(await until(2) { refused }) { waiting += " \(i)" }
            if !(await until(2) { video() == "Video Memory: \(mode)" }) { stuck += " \(i): \(video())" }
            if !(await until(2) { m.host != nil && m.renderer?.drawn === m.host }) { drawing += " \(i)" }
            if !(await until(2) { m.debugger.answered === m.host }) { debugging += " \(i)" }
            await wait(0.02 * Double(i % 7))
        }
        check("the screen goes on to the next cartridge", drawing.isEmpty, drawing)
        check("a console that's been switched off says so", waiting.isEmpty, waiting)
        check("so does video memory", stuck.isEmpty, stuck)
        check("and the debugger", debugging.isEmpty, debugging)
        for w in [Windows.ID.debugger, .video, .chips] { Windows.dismiss(w) }
        Windows.existing(.console)?.setDefaultSize(width: 960, height: 687)

        // Another cartridge, and what one keeps.
        m.open(glide)
        check("another cartridge", m.isOn && m.cartridge?.url == glide && m.error == nil, m.error ?? "")
        await wait(2)
        check("is what's in the window", m.host?.published.picture.pixels.isEmpty == false && m.title == "Glide", m.title)
        await shoot(.console, as: "console-glide")
        m.open(burrow)
        await wait(2.5)
        await shoot(.console, as: "console-game")
        let sav = m.ramURL(burrow)
        check("the battery's memory is written", await until(3) { (try? Data(contentsOf: sav))?.prefix(4) == Data("BRRW".utf8) }, sav.lastPathComponent)
        m.switchOff()
        var kept = (try? Data(contentsOf: sav)) ?? Data(count: 32768)
        kept.replaceSubrange(4..<6, with: [0x70, 0x01])
        try? kept.write(to: sav)
        m.open(burrow)
        await wait(1)
        let best = (try? await m.host?.answer { $0.object("evaluate", ["expression": "w[best]"])["value"] as? Int }) ?? nil
        check("and is there next time", best == 0x170, String(best ?? 0, radix: 16))
        Windows.open(.cartridge)
        await wait(0.6)
        await shoot(.cartridge)

        // A BIOS of the user's own: (as good as one, for this, is MacGba's with a byte changed).
        var own = (try? await m.host?.answer { s in Data(stride(from: 0, to: 16384, by: 4096).flatMap { at in
            let h = Array((s.object("peek", ["space": "bios", "address": at, "length": 4096])["hex"] as? String ?? "").utf8), d = { (c: UInt8) in c > 57 ? c - 55 : c - 48 }
            return stride(from: 0, to: h.count - 1, by: 2).map { d(h[$0]) << 4 | d(h[$0 + 1]) }
        }) }) ?? Data()
        check("the BIOS can be read", own.count == 16384)
        if own.count == 16384 { own[16383] = 1 }
        let file = folder.appendingPathComponent("Own BIOS.bin"), s = AppSettings.shared
        try? own.write(to: file)
        do { try s.addBIOS(file) } catch { check("a BIOS can be added", false, error.localizedDescription) }
        m.biosChanged()
        await wait(1)
        let used = (try? await m.host?.answer { $0.object("status")["bios"] as? String }) ?? nil
        check("a BIOS can be added, and is used", s.bioses.count == 1 && s.biosFile != nil && used != nil && used != "MacGba’s own" && m.error == nil, used ?? m.error ?? "")
        Windows.open(.bios)
        await wait(0.6)
        await shoot(.bios)
        Windows.dismiss(Windows.ID.bios)
        s.bios = ""
        m.biosChanged()
        await wait(0.3)
        check("and MacGba's own put back", m.isOn && m.error == nil, m.error ?? "")

        // Closing the window switches off; and the next one's drawn.
        Windows.dismiss(.console)
        check("closing the window switches off", await until(3) { !m.isOn })
        await wait(0.5)
        m.open(hello, resume: true)
        await wait(1.5)
        check("resumes where it was", Double(m.host?.published.now ?? 0) > 10 * h.hz, "\(Double(m.host?.published.now ?? 0) / h.hz) s")
        let resumed = m.host?.published.now ?? 0
        check("and goes on from there", await until(2) { m.host?.published.now ?? 0 > resumed + UInt64(h.hz / 2) })
        check("and the window's drawn again", m.renderer?.drawn === m.host)
        // Again, with another: what's on the screen is what's in the console.
        Windows.dismiss(.console)
        _ = await until(3) { !m.isOn }
        await wait(0.5)
        m.open(glide)
        check("and with another cartridge", await until(3) { m.host != nil && m.renderer?.drawn === m.host })
        m.open(hello)
        await wait(0.5)

        // What it won't take.
        let bad = folder.appendingPathComponent("Bad.zip")
        try? Data("PK".utf8).write(to: bad)
        m.open(bad)
        check("a file that isn't one is turned down", m.error != nil && m.cartridge?.url == hello, m.error ?? "")
        m.error = nil

        // The library.
        let rom = folder.appendingPathComponent("Super Test (Europe) [!].gba")
        _ = try? Gba.command("build", ["path": hello.path, "to": rom.path])
        let n = await GameLibrary.shared.add([folder])
        check("the library finds games in a folder", n == 1 && GameLibrary.shared.games.first?.title == "Super Test", GameLibrary.shared.games.map(\.title).joined(separator: ", "))
        for w in [Windows.ID.library, .agentSetup, .agentLog, .whatsNew] {
            Windows.open(w)
            await wait(1)
            await shoot(w)
        }
        check("no error at the end", m.error == nil, m.error ?? "")
        m.switchOff()
        check("switches off", !m.isOn)
    }

    /// The window's picture, small.
    private static func shown() -> [UInt32] {
        Machine.shared.renderer?.image(width: 480, height: 320)?.pixels ?? []
    }

    /// A menu's command, as its key would have it.
    private static func press(_ command: String, _ key: String) {
        let c = Commands.all.first { $0.id == command }
        check("\(key) is \(command)’s", c?.keys.contains(key) == true)
        g_action_group_activate_action(OpaquePointer(Application.shared.app), command, nil)
    }

    private static func debugger() async {
        let m = Machine.shared, d = m.debugger
        Windows.open(.debugger)
        await wait(1)
        m.pause()
        await wait(0.4)
        let pc = d.pc
        check("the debugger has code", d.lines.count > 10 && d.lines.contains { $0.current }, "\(d.lines.count) lines")
        check("and registers", d.main.count == 18 && d.banked.count == 6 && d.flags.count == 7, d.flags)
        d.step("into")
        check("steps", await until(2) { m.paused && d.pc != pc }, hexa(d.pc))
        let next = d.pc
        await wait(0.3)
        d.goBack("back")
        check("steps back", await until(2) { d.pc == pc }, "\(hexa(d.pc)) and \(hexa(pc))")
        await wait(0.3)
        // (Where it is could be the same after a loop: when it is can't.)
        let then = m.host?.published.now ?? 0
        press("step-into", "F7")
        let went = await until(2) { m.paused && d.pc == next && m.host?.published.now ?? 0 > then }
        check("F7 steps into", went, "\(hexa(d.pc)) and \(hexa(next))")
        await wait(0.3)
        press("step-back", "<Shift>F7")
        let returned = await until(2) { m.paused && d.pc == pc && m.host?.published.now == then }
        check("and ⇧F7 back", went && returned, "\(hexa(d.pc)) and \(hexa(pc))")
        await wait(0.3)
        d.run("add_breakpoint", ["kind": "interrupt", "source": "vblank"])
        m.resume()
        check("stops at a breakpoint", await until(2) { m.paused && m.stopReason != nil && d.breakpoints.first?.hits ?? 0 > 0 }, m.stopReason ?? "")
        d.run("delete_breakpoint", ["all": true])
        // It'll have been in the BIOS, waiting. Out of that is the program, with its source.
        for _ in 0..<4 where !d.lines.contains(where: { $0.current && $0.file?.hasSuffix(".s") == true }) {
            let from = d.pc
            d.step("out")
            _ = await until(2) { m.paused && d.pc != from }
            await wait(0.3)
        }
        check("out to its source", d.lines.contains { $0.current && $0.file?.hasSuffix(".s") == true }, hexa(d.pc))
        await wait(0.4)
        await shoot(.debugger)
        for s in DebuggerModel.spaces where s.id != "save" {
            d.space = s.id
            check("memory: \(s.name)", await until(1) { !d.memory.isEmpty })
        }
        d.space = "cpu"
        await wait(0.4)
        check("no debugger errors", d.error == nil, d.error ?? "")
        m.resume()
        for w in [Windows.ID.video, .chips] {
            Windows.open(w)
            await wait(1.2)
            await shoot(w)
        }
        // The other tabs, in windows of their own.
        await tabs(VideoWindow.Tab.allCases.map { ("video \($0.rawValue)", VideoWindow.make($0)) } + ChipsWindow.Tab.allCases.map { ("hardware \($0.rawValue)", ChipsWindow.make($0)) })
        let colours = { Set(m.host?.published.picture.pixels ?? []).count }, all = colours()
        for (page, name) in [("general", "settings"), ("picture", "settings Picture"), ("controllers", "settings Controllers"), ("bios", "settings BIOS")] { await settings(page, as: name) }
        m.hide(layers: 0x1F)
        await wait(0.3)
        let few = colours()
        check("layers can be hidden", few < all && few > 1, "\(all) colours, then \(few)")
        m.hide(layers: 0)
        for w in [Windows.ID.debugger, .video, .chips] { Windows.dismiss(w) }
        await wait(0.3)
    }

    private static func settings(_ page: String, as name: String) async {
        SettingsWindow.show(page)
        await wait(0.8)
        if let d = SettingsWindow.open { await shoot(d, as: name); d.close() } else { check("window \(name)", false) }
        await wait(0.5)
    }

    private static func tabs(_ l: [(String, Window)]) async {
        for (name, w) in l {
            w.present()
            await wait(0.8)
            await shoot(w, as: name)
            w.close()
        }
    }
}
