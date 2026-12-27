import CGba
import Foundation

public typealias JSON = [String: Any]

public struct GbaError: LocalizedError, Sendable {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
}

public struct Picture: Sendable {
    public static let width = 240, height = 160
    /// Its dots were square.
    public static let aspect = Double(width) / Double(height)
    public let width = Self.width, height = Self.height
    /// RGBA, a byte each.
    public var pixels = [UInt32](repeating: 0xFF00_0000, count: width * height)
    public var number: UInt64 = 0
    public init() {}
}

/// The buttons, as the core numbers them.
public struct PadButtons: OptionSet, Sendable, Hashable, Codable {
    public let rawValue: UInt16
    public init(rawValue: UInt16) { self.rawValue = rawValue }
    public static let names = ["a", "b", "select", "start", "right", "left", "up", "down", "r", "l"]
    public init?(name: String) {
        guard let i = Self.names.firstIndex(of: name.lowercased()) else { return nil }
        self.init(rawValue: 1 << UInt16(i))
    }
    public static let a = PadButtons(rawValue: 1), b = PadButtons(rawValue: 2), select = PadButtons(rawValue: 4), start = PadButtons(rawValue: 8)
    public static let right = PadButtons(rawValue: 0x10), left = PadButtons(rawValue: 0x20), up = PadButtons(rawValue: 0x40), down = PadButtons(rawValue: 0x80)
    public static let r = PadButtons(rawValue: 0x100), l = PadButtons(rawValue: 0x200)
}

/// A console with a cartridge in: the Rust core's session. Not thread-safe: use it from one thread at a time.
public final class Gba: @unchecked Sendable {
    public enum Stop: Int32 { case ran, frame, debugger }
    public static let soundRate = Double(GBA_SOUND_RATE)
    public static let thumbnailSize = (width: Int(GBA_THUMB_WIDTH), height: Int(GBA_THUMB_HEIGHT))

    private let s: OpaquePointer
    /// Its clocks, a second: they're what time's counted in.
    public let hz: Double
    public let refreshRate: Double

    /// A ROM, or a program's source, which is assembled. With a BIOS that's a file of the user's own, or MacGba's if there's none.
    public init(path: String, bios: String? = nil, opening: Bool = false, time: Date = .now) throws {
        var error: UnsafeMutablePointer<CChar>?
        // (Cartridges' clocks have the time it is here.)
        var how: JSON = ["path": path, "opening": opening, "time": Int(time.timeIntervalSince1970) + TimeZone.current.secondsFromGMT(for: time)]
        if let bios { how["bios"] = bios }
        let json = String(decoding: try JSONSerialization.data(withJSONObject: how), as: UTF8.self)
        guard let made = gba_new(json, &error) else { throw GbaError(Self.take(error) ?? "The console couldn’t start.") }
        s = made
        hz = gba_hz(made)
        refreshRate = gba_refresh_rate(made)
    }

    deinit { gba_free(s) }

    private static func take(_ p: UnsafeMutablePointer<CChar>?) -> String? {
        guard let p else { return nil }
        defer { gba_string_free(p) }
        return String(cString: p)
    }

    public func run(clocks: UInt64) -> Stop { Stop(rawValue: gba_run(s, clocks)) ?? .ran }
    public var now: UInt64 { gba_now(s) }
    /// The program's gone wrong: there's no code where it is.
    public var isCrashed: Bool { gba_crashed(s) }

    public func picture() -> Picture {
        var p = Picture(), w: UInt32 = 0, h: UInt32 = 0
        guard let px = gba_frame(s, &w, &h, &p.number), w == p.width, h == p.height else { return p }
        p.pixels = Array(UnsafeBufferPointer(start: px, count: p.width * p.height))
        return p
    }

    /// Video memory as a picture: "tiles", "map", "sprites", "sprite", "palette" or "screen".
    public func picture(of what: String, _ arguments: JSON = [:]) -> (width: Int, height: Int, pixels: [UInt32])? {
        guard let json = try? JSONSerialization.data(withJSONObject: arguments) else { return nil }
        var w: UInt32 = 0, h: UInt32 = 0, n = 0
        guard let p = gba_picture(s, what, String(decoding: json, as: UTF8.self), &w, &h, &n) else { return nil }
        defer { gba_bytes_free(p, n) }
        let px = [UInt32](unsafeUninitializedCapacity: n / 4) { b, count in
            memcpy(b.baseAddress!, p, n / 4 * 4)
            count = n / 4
        }
        return (Int(w), Int(h), px)
    }

    /// `soundRate` a second, left and right.
    public func takeAudio(_ buffer: inout [Int16]) -> Int {
        buffer.withUnsafeMutableBufferPointer { gba_audio(s, $0.baseAddress, $0.count) }
    }

    public func input(_ b: PadButtons) { gba_input(s, b.rawValue) }

    // MARK: Commands

    private static func command(_ s: OpaquePointer?, _ name: String, _ arguments: JSON) throws -> Any {
        let json = try JSONSerialization.data(withJSONObject: arguments)
        let reply = take(gba_command(s, name, String(decoding: json, as: UTF8.self))) ?? "{}"
        let r = try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? JSON ?? [:]
        if let e = r["error"] as? String { throw GbaError(e) }
        return r["ok"] ?? NSNull()
    }

    @discardableResult
    public func command(_ name: String, _ arguments: JSON = [:]) throws -> Any { try Self.command(s, name, arguments) }
    public func object(_ name: String, _ arguments: JSON = [:]) -> JSON { (try? command(name, arguments)) as? JSON ?? [:] }
    public func list(_ name: String, _ arguments: JSON = [:]) -> [JSON] { (try? command(name, arguments)) as? [JSON] ?? [] }
    /// The few commands that don't need a console: "look", "build", "buttons", "bios".
    @discardableResult
    public static func command(_ name: String, _ arguments: JSON = [:]) throws -> Any { try command(nil, name, arguments) }

    /// Memory as the processor sees it, but without setting anything off.
    public func peek(_ address: UInt32, _ count: Int) -> [UInt8] {
        var b = [UInt8](repeating: 0, count: count)
        gba_peek(s, address, &b, count)
        return b
    }
    @discardableResult
    public func poke(_ address: UInt32, _ bytes: [UInt8]) -> Bool { gba_poke(s, address, bytes, bytes.count) }

    // MARK: States, and what the cartridge keeps

    private func data(_ get: (UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<UInt8>?) -> Data {
        var n = 0
        guard let p = get(&n) else { return Data() }
        defer { gba_bytes_free(p, n) }
        return Data(bytes: p, count: n)
    }
    public func saveState() -> Data { data { gba_save_state(s, $0) } }
    public func loadState(_ d: Data) throws {
        let e = d.withUnsafeBytes { gba_load_state(s, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
        if let e = Self.take(e) { throw GbaError(e) }
    }
    /// The cartridge's own memory: empty if it hasn't any.
    public var ram: Data { data { gba_ram(s, $0) } }
    @discardableResult
    public func loadRAM(_ d: Data) -> Bool {
        d.withUnsafeBytes { gba_load_ram(s, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
    }

    public func thumbnail(_ index: Int) -> (at: UInt64, pixels: [UInt32]) {
        var p = [UInt32](repeating: 0, count: Self.thumbnailSize.width * Self.thumbnailSize.height)
        return (gba_thumbnail(s, index, &p), p)
    }
}
