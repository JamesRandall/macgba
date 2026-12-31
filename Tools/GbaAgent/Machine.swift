import Foundation
import GbaKit

/// What agent tools and the debug adapter drive: a console of their own, or the app's.
public protocol AgentMachine: AnyObject {
    /// Uses the console between slices of emulation. Fails if there's no cartridge in.
    func use<T>(_ body: @escaping (Gba) throws -> T) throws -> T
    /// Runs on for up to so many emulated seconds, with these buttons held, if it's said.
    /// Returns why the debugger stopped it, if it did.
    func advance(seconds: Double, buttons: PadButtons?) throws -> [String: Any]?
    /// The console's its own to run, between calls. (An app can be paused.)
    func setRunning(_ running: Bool) throws
    var isRunning: Bool { get }
    /// Runs at its own speed for as long as `going` says (it’s asked many
    /// times a second), or until it’s stopped. Returns why the debugger did.
    func runOn(while going: () -> Bool) throws -> [String: Any]?
    /// Ends an `advance` early.
    func interrupt()
    /// Puts a cartridge in and switches on, as the user would. Says what it is.
    func open(_ path: String) throws -> Any
}

public let noCartridge = GbaError("There’s no cartridge in: use “open” first.")

/// A console without a window, which only runs when asked.
public final class HeadlessMachine: AgentMachine, @unchecked Sendable {
    private var gba: Gba?
    private let lock = NSRecursiveLock()

    /// A file with a console's own BIOS, to use instead of MacGba's.
    private let bios: String?
    public init(bios: String? = nil) { self.bios = bios }

    public func use<T>(_ body: @escaping (Gba) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        guard let gba else { throw noCartridge }
        return try body(gba)
    }

    /// (From another thread, to stop a long run.)
    private var interrupted = false
    public func interrupt() { interrupted = true }

    public func advance(seconds: Double, buttons: PadButtons?) throws -> [String: Any]? {
        lock.lock(); defer { lock.unlock() }
        guard let gba else { throw noCartridge }
        interrupted = false
        if let buttons { gba.input(buttons) }
        defer { if buttons != nil { gba.input([]) } }
        let end = gba.now + UInt64(max(0, seconds) * gba.hz)
        var sound = [Int16](repeating: 0, count: 32768)
        while gba.now < end, !interrupted {
            let stop = gba.run(clocks: min(end - gba.now, 300_000))
            _ = gba.takeAudio(&sound)
            if stop == .debugger { return gba.object("stop_reason") }
        }
        return nil
    }

    public func runOn(while going: () -> Bool) throws -> [String: Any]? {
        var next = Date()
        while going() {
            if let why = try advance(seconds: 1 / 50.0, buttons: nil) { return why }
            next += 1 / 50.0
            let wait = next.timeIntervalSinceNow
            if wait > 0 { Thread.sleep(forTimeInterval: wait) } else if wait < -0.5 { next = Date() }
        }
        return nil
    }

    public func setRunning(_ running: Bool) throws {
        if running { throw GbaError("This console has no window, so it only runs while a tool runs it: use “run”.") }
    }
    public var isRunning: Bool { false }

    public func open(_ path: String) throws -> Any {
        let s = try Gba(path: path, bios: bios)
        lock.lock(); defer { lock.unlock() }
        gba = s
        return try s.command("cartridge")
    }
}

/// Source that's assembled as it's opened.
public func isSource(_ path: String) -> Bool { ["s", "asm"].contains((path as NSString).pathExtension.lowercased()) }

public enum AgentPaths {
    #if os(Linux)
    /// The XDG data folder's.
    public static var supportDirectory: String {
        let data = ProcessInfo.processInfo.environment["XDG_DATA_HOME"].flatMap { $0.hasPrefix("/") ? $0 : nil } ?? NSHomeDirectory() + "/.local/share"
        return data + "/MacGba"
    }
    #else
    public static var supportDirectory: String { NSHomeDirectory() + "/Library/Application Support/MacGba" }
    #endif
}
