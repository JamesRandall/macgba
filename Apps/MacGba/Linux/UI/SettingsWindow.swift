import GbaKit
import CGtk
import Foundation

@MainActor
enum SettingsWindow {
    private static var s: AppSettings { .shared }
    private static var m: Machine { .shared }
    private(set) static var open: Dialog?

    static func show(_ page: String = "general") {
        if open != nil { return }
        let pages = ViewStack().add(general(), name: "general", title: "General", icon: "preferences-system-symbolic")
            .add(picture(), name: "picture", title: "Picture & Sound", icon: "video-display-symbolic").add(controllers(), name: "controllers", title: "Controllers", icon: "input-gaming-symbolic").add(BIOSWindow.page(), name: "bios", title: "BIOS", icon: "application-x-firmware-symbolic")
        pages.visible = page
        let d = Dialog(title: "Preferences", content: ToolbarView(content: pages).top(HeaderBar(title: pages.switcher(narrow: true))), width: 740, height: 620)
        open = d
        d.onClosed { open = nil }
        d.present(over: Ask.parent)
    }

    /// A switch for a setting, that follows it wherever it's changed.
    static func toggle(_ title: String, _ about: String? = nil, _ path: ReferenceWritableKeyPath<AppSettings, Bool>, _ then: @escaping () -> Void = {}) -> SwitchRow {
        let r = SwitchRow(title, subtitle: about, isOn: s[keyPath: path]) { if s[keyPath: path] != $0 { s[keyPath: path] = $0; then() } }
        r.track { r.isOn = s[keyPath: path] }
        return r
    }
    static func pick<T: Equatable>(_ title: String, _ about: String? = nil, _ all: [(T, String)], _ path: ReferenceWritableKeyPath<AppSettings, T>, _ then: @escaping () -> Void = {}) -> ComboRow {
        let r = ComboRow(title, subtitle: about, items: all.map(\.1), selected: all.firstIndex { $0.0 == s[keyPath: path] } ?? 0) { if s[keyPath: path] != all[$0].0 { s[keyPath: path] = all[$0].0; then() } }
        linux_preferences_combo_row_full_labels(cast(r.widget))
        r.track { r.selected = all.firstIndex { $0.0 == s[keyPath: path] } ?? 0 }
        return r
    }
    private static func general() -> Widget {
        let all = LaunchScreen.allCases
        return PreferencesPage {
            PreferencesGroup {
                ComboRow("When \(App.name) opens, show", items: all.map(\.title), selected: all.firstIndex(of: LaunchScreen.preference) ?? 0) { AppSettings.store.set(all[$0].rawValue, forKey: LaunchScreen.key) }
                Updates.row()
            }
            PreferencesGroup(title: "Running") {
                toggle("Rewind", "Keeps the last minute, to go back to and for the debugger’s backwards steps.", \.rewindEnabled) { m.optionsChanged() }
                toggle("Pause when \(App.name)’s in the background", nil, \.pauseInBackground)
            }
            PreferencesGroup(title: "AI Agents") {
                toggle("Let agents attach", "Programs on this computer, run by you, can work the console with MCP. Changes when \(App.name) next opens.", \.servesAgents)
            }
        }
    }

    private static func picture() -> Widget {
        let volume = Scale(value: s.volume, range: 0...1, step: 0.05) { s.volume = $0; m.applyVolume() }.drawValue(false).size(width: 240).accessibleLabel("Volume")
        return PreferencesPage {
            PreferencesGroup(title: "Picture") {
                pick("Style", nil, DisplayStyle.allCases.map { ($0, $0.name) }, \.displayStyle)
                toggle("Colours as its own screen had them", "It was dark, so games were often drawn too bright to make up for it.", \.screenColours)
            }
            PreferencesGroup(title: "Sound") {
                ActionRow("Volume").suffix(volume)
                toggle("Mute", nil, \.muted) { m.applyVolume() }
            }
        }
    }

    private static func controllers() -> Widget {
        let connected = ActionRow("Connected")
        connected.track { let n = InputCenter.shared.names; connected.subtitle = n.isEmpty ? "None: use the keyboard" : n.joined(separator: ", ") }
        return PreferencesPage {
            PreferencesGroup(title: "Controllers", description: "Any controller that works with your computer works here. The two buttons nearest the bottom are B and A, and so are the two above them.") { connected }
            PreferencesGroup(title: "Keyboard", description: "Click a key to change it. Backspace clears it, and Esc leaves it as it was.") { KeyRows.make(KeyAction.allCases) }.headerSuffix(Button("Restore Defaults") { s.keyMap = KeyAction.standard }.style("flat"))
        }
    }
}

/// Which keys do what, to change.
@MainActor
enum KeyRows {
    private static var s: AppSettings { .shared }
    static func make(_ all: [KeyAction]) -> [Widget] { all.map(row) }
    private static func row(_ a: KeyAction) -> Widget {
        let b = Button().align(vertical: GTK_ALIGN_CENTER).size(width: 130)
        var waiting = false
        func label() {
            let k = s.keyMap.filter { $0.value == a }.keys.sorted().map(KeyAction.keyName)
            b.label = waiting ? "Press a key…" : k.isEmpty ? "—" : k.joined(separator: ", ")
        }
        b.track { label() }
        b.onClicked { waiting = true; b.grabFocus(); label() }
        let keys = KeyController()
        keys.phase(GTK_PHASE_CAPTURE)
        keys.onPressed { _, code, _ in
            guard waiting, let k = PCKeys.macCode(code) else { return false }
            waiting = false
            var m = s.keyMap.filter { $0.value != a }
            if k != 51 { m[k] = a }
            if k != 53 { s.keyMap = m }
            label()
            return true
        }
        b.add(keys)
        let focus = FocusController()
        focus.onLeave { waiting = false; label() }
        b.add(focus)
        return ActionRow(a.name).suffix(b)
    }
}

/// MacGba's own BIOS, or one copied from the user's own console: a window, and a page of Preferences.
@MainActor
enum BIOSWindow {
    static func make() -> Window { toolWindow("The Console’s BIOS", 580, 480, page()) }

    static func page() -> Widget {
        let s = AppSettings.shared
        let group = PreferencesGroup(title: "The Console’s BIOS", description: "Games run on \(App.name)’s own, which does what the console’s does. Nintendo’s can’t be included, but if you have a console you can copy its BIOS to a file and add it here. Changing it starts the game again.")
        var rows: [Widget] = [], radios: [(file: String, button: CheckButton)] = []
        func choose(_ file: String) { if s.bios != file { s.bios = file; Machine.shared.biosChanged() } }
        func list() {
            rows.forEach(group.remove)
            (rows, radios) = ([], [])
            for (file, name, about) in [("", "\(App.name)’s own", "Written for \(App.name), and part of it")] + s.bioses.map({ ($0.file, $0.name, $0.file) }) {
                let b = CheckButton("", isOn: s.bios == file) { if $0 { choose(file) } }.align(vertical: GTK_ALIGN_CENTER)
                if let first = radios.first { b.group(with: first.button) }
                b.accessibleLabel(name)
                radios.append((file, b))
                rows.append(ActionRow(name, subtitle: about).prefix(b).activates(b))
            }
            rows.forEach(group.add)
        }
        func add(_ u: URL) { do { try s.addBIOS(u); list(); Machine.shared.biosChanged() } catch { Ask.tell("The Console’s BIOS", error.localizedDescription) } }
        list()
        let opening = PreferencesGroup { SettingsWindow.toggle("Show its opening", "The one from when you switch on. Homebrew that hasn’t the logo it looks for won’t get past it.", \.showsOpening) }
        let page = PreferencesPage {
            group
            PreferencesGroup { ButtonRow("Add a BIOS…", icon: "list-add-symbolic") { Platform.choose([], "Choose a Game Boy Advance BIOS: a 16K file", add) } }
            opening
        }
        // (It's in two places, so it follows what's chosen in the other.)
        page.track {
            let now = s.bios
            opening.isVisible = !now.isEmpty
            if radios.contains(where: { $0.file == now }) { radios.forEach { if $0.file == now { $0.button.isOn = true } } } else { MainLoop.after(0) { list() } }
        }
        page.onDropFiles { u, _, _ in u.first.map(add); return true }
        return page
    }
}
