import GbaKit
import CGtk
import Foundation

/// What's in the slot: what the cartridge says about itself, and what it's kept.
@MainActor
enum CartridgeWindow {
    private static var m: Machine { .shared }

    static func make() -> Window {
        let bin = Bin()
        let bar = HeaderBar().end(Button(icon: "folder-symbolic") { Platform.open(Machine.savesFolder) }.tooltip("Show every game’s saves"))
        let w = toolWindow("Cartridge", 560, 680, header: bar, bin.expand())
        w.track {
            w.title = m.isOn ? m.title : "Cartridge"
            bin.child = m.cartridge.map(page) ?? StatusPage(icon: "applications-games-symbolic", title: "No cartridge", description: "Put one in, and this is where to see what’s inside it.")
        }
        return w
    }

    private static func fact(_ n: String, _ v: String) -> ActionRow { ActionRow(n, subtitle: v).property().subtitleSelectable() }

    private static func page(_ c: Machine.Cartridge) -> Widget {
        let j = c.json, ram = j["ram"] as? Int ?? 0, multiboot = j["multiboot"] as? Bool == true, ok = j["checksumOK"] as? Bool ?? false
        return PreferencesPage {
            PreferencesGroup(title: "Cartridge") {
                fact("Calls itself", words(j["title"]))
                if let r = j["region"] as? String, !r.isEmpty { fact("Sold in", r) }
                if !words(j["code"]).isEmpty { fact("Code", words(j["code"])) }
                if !words(j["maker"]).isEmpty { fact("Maker’s code", words(j["maker"])) }
                fact("Version", "1.\(j["version"] as? Int ?? 0)")
                fact("File", c.url.lastPathComponent).suffix(Button(icon: "folder-open-symbolic") { Platform.reveal(c.url) }.style("flat").align(vertical: GTK_ALIGN_CENTER).tooltip("Show in Files"))
            }
            PreferencesGroup(title: "Inside") {
                fact(multiboot ? "Program" : "ROM", size(j["size"] as? Int ?? 0) + (multiboot ? ", run from the console’s memory" : ""))
                fact("Saves in", ram == 0 ? "Nothing" : "\(c.save), \(size(ram))")
                fact("Clock", j["clock"] as? Bool == true ? "Yes, set by your computer’s" : "None")
                fact("Header’s checksum", String(format: "0x%02X", j["checksum"] as? Int ?? 0) + (ok ? ", and it adds up" : ", which doesn’t add up. A real console would mind; \(App.name) doesn’t"))
            }
            if ram > 0 {
                PreferencesGroup(title: "Saved Games", description: "Written as the game does it, and put back when it’s next played. The files are .sav, as other emulators use.") {
                    fact("Kept in", m.ramURL(c.url).lastPathComponent)
                    ButtonRow("Save a Copy…") { m.exportRAM() }
                    ButtonRow("Load…") { m.importRAM() }
                    ButtonRow("Clear…") {
                        Ask.confirm("Clear what this cartridge has saved?", "Every saved game in it is lost, and it’s switched off and on. This can’t be undone.", "_Clear") { m.clearRAM() }
                    }.style("destructive-action")
                }
            } else { PreferencesGroup(title: "Saved Games", description: "This one hasn’t anywhere to save.") }
        }
    }
    private static func words(_ v: Any?) -> String { (v as? String ?? "").trimmingCharacters(in: .whitespaces) }
    static func size(_ n: Int) -> String { n >= 1 << 20 ? "\((Double(n) / Double(1 << 20)).formatted(.number.precision(.fractionLength(0...1)))) MB" : n >= 1024 ? "\(n / 1024) KB" : "\(n) bytes" }
}
