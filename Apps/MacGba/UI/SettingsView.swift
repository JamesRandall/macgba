import GameController
import GbaKit
import SwiftUI
import UniformTypeIdentifiers

struct SettingsView: View {
    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") { GeneralSettings() }
            Tab("Picture & Sound", systemImage: "display") { PictureSettings() }
            Tab("Controllers", systemImage: "gamecontroller") { ControllerSettings() }
            Tab("BIOS", systemImage: "memorychip") { BIOSView() }
        }
        .frame(width: 580)
    }
}

private struct GeneralSettings: View {
    @State private var s = AppSettings.shared
    @AppStorage(LaunchScreen.key, store: AppSettings.store) private var launch = LaunchScreen.preference
    var body: some View {
        Form {
            Picker("When MacGba opens, show", selection: $launch) { ForEach(LaunchScreen.allCases) { Text($0.title).tag($0) } }
            Section("Running") {
                Toggle(isOn: $s.rewindEnabled) { Text("Rewind"); Text("Keeps the last minute, to go back to and for the debugger’s backwards steps.") }.onChange(of: s.rewindEnabled) { Machine.shared.optionsChanged() }
                Toggle("Pause when MacGba’s in the background", isOn: $s.pauseInBackground)
            }
            Section("AI Agents") {
                Toggle(isOn: $s.servesAgents) { Text("Let agents attach"); Text("Programs on this Mac, run by you, can work the console with MCP. Changes when MacGba next opens.") }
            }
        }.formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
    }
}

private struct PictureSettings: View {
    @State private var s = AppSettings.shared
    var body: some View {
        Form {
            Section("Picture") {
                Picker("Style", selection: $s.displayStyle) { ForEach(DisplayStyle.allCases) { Text($0.name).tag($0) } }.pickerStyle(.segmented)
                Toggle(isOn: $s.screenColours) { Text("Colours as its own screen had them"); Text("It was dark, so games were often drawn too bright to make up for it.") }
            }
            Section("Sound") {
                Slider(value: $s.volume, in: 0...1) { Text("Volume") } minimumValueLabel: { Image(systemName: "speaker") } maximumValueLabel: { Image(systemName: "speaker.wave.3") }
                    .onChange(of: s.volume) { Machine.shared.applyVolume() }
                Toggle("Mute", isOn: $s.muted).onChange(of: s.muted) { Machine.shared.applyVolume() }
            }
        }.formStyle(.grouped).fixedSize(horizontal: false, vertical: true)
    }
}

private struct ControllerSettings: View {
    @State private var s = AppSettings.shared
    @State private var waiting: KeyAction?
    @State private var monitor: Any?
    @State private var connected: [String] = []
    private let columns = [GridItem(.flexible(), spacing: 20), GridItem(.flexible())]

    var body: some View {
        Form {
            Section {
                LabeledContent("Connected", value: connected.isEmpty ? "None: use the keyboard" : connected.joined(separator: ", "))
            } header: { Text("Controllers") } footer: { Text("Any controller that works with your Mac works here. The two buttons nearest the bottom are B and A, and so are the two above them.").foregroundStyle(.secondary) }
            Section {
                LazyVGrid(columns: columns, spacing: 6) {
                    ForEach(KeyAction.allCases) { a in
                        HStack {
                            Text(a.name)
                            Spacer()
                            Button(waiting == a ? "Press a key…" : keys(a)) { wait(a) }.frame(minWidth: 90).foregroundStyle(waiting == a ? Color.accentColor : .primary)
                        }.font(.callout)
                    }
                }
            } header: { HStack { Text("Keyboard"); Spacer(); Button("Restore Defaults") { s.keyMap = KeyAction.standard } } } footer: { Text("Delete clears a key.").foregroundStyle(.secondary) }
        }
        .formStyle(.grouped).frame(height: 520)
        .onAppear { list() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidConnect)) { _ in list() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidDisconnect)) { _ in list() }
        .onDisappear { stop() }
    }
    private func list() { connected = GCController.controllers().map { $0.vendorName ?? "Controller" } }
    private func keys(_ a: KeyAction) -> String {
        let k = s.keyMap.filter { $0.value == a }.keys.sorted().map(KeyAction.keyName)
        return k.isEmpty ? "—" : k.joined(separator: ", ")
    }
    private func wait(_ a: KeyAction) {
        stop()
        waiting = a
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged]) { e in
            if e.type == .flagsChanged, e.modifierFlags.isDisjoint(with: [.shift, .control, .option]) { return e }
            var m = s.keyMap.filter { $0.value != a }
            if e.keyCode != 51 { m[e.keyCode] = a }
            if e.keyCode != 53 { s.keyMap = m }
            stop()
            return nil
        }
    }
    private func stop() { if let monitor { NSEvent.removeMonitor(monitor) }; monitor = nil; waiting = nil }
}

struct BIOSView: View {
    @State private var s = AppSettings.shared
    @State private var list: [AppSettings.BIOS] = []
    @State private var error: String?
    var body: some View {
        Form {
            Section {
                Picker("BIOS", selection: Binding(get: { s.bios }, set: { s.bios = $0; Machine.shared.biosChanged() })) {
                    VStack(alignment: .leading) { Text("MacGba’s own"); Text("Written for MacGba, and part of it").font(.caption).foregroundStyle(.secondary) }.tag("")
                    ForEach(list) { b in VStack(alignment: .leading) { Text(b.name); Text(b.file).font(.caption).foregroundStyle(.secondary) }.tag(b.file) }
                }.pickerStyle(.radioGroup).labelsHidden()
                Button("Add a BIOS…") { choose() }
                if let error { Text(error).foregroundStyle(.red) }
            } header: { Text("The Console’s BIOS") } footer: {
                Text("Games run on MacGba’s own, which does what the console’s does. Nintendo’s can’t be included, but if you have a console you can copy its BIOS to a file and add it here. Changing it starts the game again.").foregroundStyle(.secondary)
            }
            if !s.bios.isEmpty {
                Section { Toggle(isOn: $s.showsOpening) { Text("Show its opening"); Text("The one from when you switch on. Homebrew that hasn’t the logo it looks for won’t get past it.") } }
            }
        }
        .formStyle(.grouped).frame(width: 540).fixedSize(horizontal: false, vertical: true)
        .onAppear { list = s.bioses }
        .dropDestination(for: URL.self) { u, _ in u.first.map(add); return true }
    }
    private func choose() {
        let p = NSOpenPanel()
        p.message = "Choose a Game Boy Advance BIOS: a 16K file"
        if p.runModal() == .OK, let u = p.url { add(u) }
    }
    private func add(_ u: URL) {
        do { try s.addBIOS(u); list = s.bioses; error = nil; Machine.shared.biosChanged() } catch { self.error = error.localizedDescription }
    }
}
