import Foundation
import GbaKit
import Testing
@testable import GbaAgent

private let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
private let burrow = root.appendingPathComponent("resources/programs/Burrow.s").path

private func tools(_ open: Bool = true) throws -> GbaTools {
    let t = GbaTools(machine: HeadlessMachine())
    if open { #expect(t.call("open", ["path": burrow])["isError"] == nil) }
    return t
}
private func text(_ r: [String: Any]) -> String {
    (r["content"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }.joined()
}

@Test func everyToolHasAGoodSchema() throws {
    let l = try tools(false).toolList
    #expect(Set(l.map { $0["name"] as! String }).count == l.count)
    #expect(JSONSerialization.isValidJSONObject(l))
    for t in l {
        let s = t["inputSchema"] as! [String: Any], p = s["properties"] as! [String: Any]
        for r in s["required"] as! [String] { #expect(p[r] != nil, "\(t["name"]!) requires \(r)") }
    }
}

@Test func debugsAProgram() throws {
    let t = try tools()
    #expect(text(t.call("run", ["seconds": 1.007])).contains("frame"))
    // A little loop in memory, that counts in r0.
    #expect(t.call("assemble", ["address": "0x02008000", "thumb": true, "source": "mov r0, #0\nloop: add r0, #1\nb loop", "write": true])["isError"] == nil)
    _ = t.call("add_symbol", ["name": "counting", "address": 0x0200_8002])
    _ = t.call("set_register", ["name": "pc", "value": "0x02008001"])
    _ = t.call("add_breakpoint", ["address": "counting", "condition": "r0 == 9"])
    let r = text(t.call("continue", [:]))
    #expect(r.contains("counting"), "\(r)")
    #expect(text(t.call("evaluate", ["expression": "r0"])).contains("9"))
    #expect(text(t.call("disassemble", ["count": 1])).contains("add"))
    #expect(t.call("step_back", ["count": 2])["isError"] == nil)
    #expect(text(t.call("evaluate", ["expression": "r0"])).contains("8"))
    let shot = (t.call("screenshot", [:])["content"] as! [[String: Any]])[0]
    #expect(Data(base64Encoded: shot["data"] as! String)!.starts(with: [0x89, 0x50, 0x4E, 0x47]))
}

@Test func mistakesAreExplained() throws {
    let t = try tools()
    for (n, a) in [("nope", [:]), ("press", ["buttons": ["fire"]]), ("open", [:]), ("open", ["path": "/nowhere.gba"]), ("evaluate", ["expression": "1 +"])] as [(String, [String: Any])] {
        let r = t.call(n, a)
        #expect(r["isError"] as? Bool == true && !text(r).isEmpty, "\(n)")
    }
}

@Test func needsACartridge() throws {
    let r = try tools(false).call("run", ["seconds": 1])
    #expect(r["isError"] as? Bool == true && text(r).contains("artridge"))
}

@Test func theBIOSCanBeTheUsersOwn() throws {
    // (Any 16K that starts with a jump will do, to see that it's the one that's used.)
    let own = FileManager.default.temporaryDirectory.appendingPathComponent("macgba-\(UUID()).bin")
    defer { try? FileManager.default.removeItem(at: own) }
    try Data([0x06, 0, 0, 0xEA] + (4..<16384).map { UInt8(truncatingIfNeeded: $0) }).write(to: own)
    let t = GbaTools(machine: HeadlessMachine(bios: own.path))
    #expect(t.call("open", ["path": burrow])["isError"] == nil)
    #expect(text(t.call("read_memory", ["space": "bios", "address": 0, "length": 4])).contains("06 00 00 EA"))
}
