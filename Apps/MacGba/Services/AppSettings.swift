import Foundation
import GbaKit
import Observation

/// What Settings remembers.
@MainActor @Observable
final class AppSettings {
    static let shared = AppSettings()
    /// Self-tests keep their settings (and files) apart from the user's.
    nonisolated static let selfTestFolder: URL? = ProcessInfo.processInfo.environment["MACGBA_SELFTEST"].map { URL(fileURLWithPath: $0) }
    nonisolated static var isSelfTest: Bool { selfTestFolder != nil }
    nonisolated(unsafe) static let store: UserDefaults = {
        #if os(Linux)
        guard isSelfTest else { return KeptDefaults(suiteName: nil)! }
        #else
        guard isSelfTest else { return .standard }
        #endif
        let d = UserDefaults(suiteName: "com.accidentalfish.macgba.selftest")!
        d.removePersistentDomain(forName: "com.accidentalfish.macgba.selftest")
        return d
    }()
    /// Application Support/MacGba.
    nonisolated static let folder: URL = {
        let base = selfTestFolder?.appendingPathComponent("Support")
            ?? URL.applicationSupportDirectory.appendingPathComponent("MacGba")
        try? FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
        return base
    }()
    nonisolated static func folder(_ name: String) -> URL {
        let u = folder.appendingPathComponent(name)
        try? FileManager.default.createDirectory(at: u, withIntermediateDirectories: true)
        return u
    }

    private static func get<T>(_ key: String, _ or: T) -> T { store.object(forKey: key) as? T ?? or }
    private static func set(_ key: String, _ v: Any?) { store.set(v, forKey: key) }

    var displayStyle = DisplayStyle(rawValue: get("displayStyle", "")) ?? .lcd { didSet { Self.set("displayStyle", displayStyle.rawValue) } }
    /// Duller, as the console's own screen had them, and as many games allow for.
    var screenColours = get("screenColours", false) { didSet { Self.set("screenColours", screenColours) } }
    var volume = get("volume", 0.8) { didSet { Self.set("volume", volume) } }
    var muted = get("muted", false) { didSet { Self.set("muted", muted) } }
    /// A BIOS file's name in the BIOS folder; empty is MacGba's own.
    var bios = get("bios", "") { didSet { Self.set("bios", bios) } }
    /// Whether games start with that BIOS's opening.
    var showsOpening = get("showsOpening", true) { didSet { Self.set("showsOpening", showsOpening) } }
    var rewindEnabled = get("rewind", true) { didSet { Self.set("rewind", rewindEnabled) } }
    var pauseInBackground = get("pauseInBackground", false) { didSet { Self.set("pauseInBackground", pauseInBackground) } }
    var servesAgents = get("servesAgents", true) { didSet { Self.set("servesAgents", servesAgents) } }
    var recentGames: [String] = get("recentGames", []) { didSet { Self.set("recentGames", recentGames) } }
    var keyMap: [UInt16: KeyAction] = KeyAction.load() { didSet { KeyAction.save(keyMap) } }

    func remember(_ game: URL) {
        recentGames = Array(([game.path] + recentGames.filter { $0 != game.path }).prefix(12))
    }

    // MARK: BIOSes

    static var biosFolder: URL { folder("BIOS") }
    struct BIOS: Identifiable, Hashable { let file: String, name: String; var id: String { file } }
    private static func look(_ u: URL) -> JSON? { (try? Gba.command("bios", ["path": u.path])) as? JSON }
    var bioses: [BIOS] {
        let files = (try? FileManager.default.contentsOfDirectory(at: Self.biosFolder, includingPropertiesForKeys: nil)) ?? []
        return files.compactMap { u in
            guard let r = Self.look(u), r["valid"] as? Bool == true else { return nil }
            return BIOS(file: u.lastPathComponent, name: r["name"] as? String ?? u.lastPathComponent)
        }.sorted { $0.file < $1.file }
    }
    func addBIOS(_ u: URL) throws {
        guard Self.look(u)?["valid"] as? Bool == true else { throw GbaError("“\(u.lastPathComponent)” isn’t a Game Boy Advance BIOS: they’re exactly 16K.") }
        let to = Self.biosFolder.appendingPathComponent(u.lastPathComponent)
        if to.standardizedFileURL != u.standardizedFileURL {
            try? FileManager.default.removeItem(at: to)
            try FileManager.default.copyItem(at: u, to: to)
        }
        bios = u.lastPathComponent
    }
    /// The one that's chosen, if it's there still.
    var biosFile: URL? {
        let u = Self.biosFolder.appendingPathComponent(bios)
        return !bios.isEmpty && FileManager.default.fileExists(atPath: u.path) ? u : nil
    }

    /// Something that comes with the app: in its Resources, or in the source tree's.
    nonisolated static func resource(_ name: String) -> URL? {
        #if os(Linux)
        Files.shared(name, source: "resources/" + name)
        #else
        [Bundle.main.resourceURL, URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../resources").standardized]
            .compactMap { $0?.appendingPathComponent(name) }.first { FileManager.default.fileExists(atPath: $0.path) }
        #endif
    }
}

enum DisplayStyle: String, CaseIterable, Identifiable {
    case sharp, smooth, lcd
    var id: Self { self }
    var name: String {
        switch self {
        case .sharp: "Sharp Pixels"
        case .smooth: "Smooth"
        case .lcd: "LCD"
        }
    }
}
