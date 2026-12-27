import Foundation
import GbaAgent
import GbaKit

let help = """
macgba-mcp: MacGba for AI agents (MCP) and editors (DAP), over standard input and output.

  macgba-mcp --attach        Drive the console in the MacGba window (the app must be open)
  macgba-mcp                 Drive a console of its own, without a window
  macgba-mcp --dap           Be a debug adapter, for VS Code and other editors
  macgba-mcp --dap --attach  …debugging in the MacGba window

  --bios FILE                For a console of its own: use a real one’s BIOS, copied from it, and not MacGba’s
"""

var arguments = Array(CommandLine.arguments.dropFirst())
func fail(_ s: String) -> Never { FileHandle.standardError.write(Data((s + "\n").utf8)); exit(1) }

var bios: String?
if let i = arguments.firstIndex(of: "--bios") {
    guard arguments.indices.contains(i + 1) else { fail("--bios needs a file.") }
    bios = arguments[i + 1]
    arguments.removeSubrange(i...i + 1)
    guard (try? Gba.command("bios", ["path": bios!]) as? JSON)?["valid"] as? Bool == true else { fail("“\(bios!)” isn’t a Game Boy Advance BIOS: they’re exactly 16K.") }
    if arguments.contains("--attach") { fail("The console in the window has the BIOS that’s chosen in MacGba’s settings.") }
}

if arguments.contains("--help") || arguments.contains("-h") {
    print(help)
} else if let odd = arguments.first(where: { !["--attach", "--dap"].contains($0) }) {
    fail("There’s no “\(odd)” option.\n\n\(help)")
} else if arguments.contains("--attach"), arguments.contains("--dap") {
    do { try DAPRelay.run() } catch { fail(error.localizedDescription) }
} else if arguments.contains("--attach") {
    MCPServer(tools: AppConnection(), instructions: agentInstructions).run()
} else if arguments.contains("--dap") {
    DAPServer(machine: HeadlessMachine(bios: bios)).run()
} else {
    MCPServer(tools: GbaTools(machine: HeadlessMachine(bios: bios)), instructions: agentInstructions).run()
}
