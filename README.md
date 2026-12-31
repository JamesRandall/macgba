# MacGba

A Game Boy Advance emulator for the Mac and Linux: a Rust core with a native app for each (SwiftUI and Metal, or GTK 4 and libadwaita), a Game Library, a debugger that steps backwards, and an MCP server for AI agents.

![The welcome screen](docs/welcome.jpg)

It comes with three small programs of its own, so there's something to run. It doesn't come with games: use cartridges you own.

MacGba is a sibling of the [Acorn Playground](https://acornplayground.org) emulators, and is built the way they are:

- **[MacBeeb](https://github.com/acorn-playground/macbeeb)**: the BBC Micro
- **[MacElk](https://github.com/acorn-playground/macelk)**: the Acorn Electron
- **[MacArch](https://github.com/acorn-playground/macarch)**: the Acorn Archimedes

You can try all three in your browser at [acornplayground.org](https://acornplayground.org).

## Build and run

You need macOS 26, Xcode 26 and Rust (`rustup`, with the `aarch64-apple-darwin` target, and `x86_64-apple-darwin` for universal builds).

```sh
scripts/build-app.sh && open build/MacGba.app
DEV=1 scripts/build-app.sh      # while working on it: quicker
```

`scripts/release.sh` makes a signed and notarised release.

### On Linux

MacGba is a GNOME app on Linux, with the same core, library, debugger and agent tools. Releases have a `.deb` for Ubuntu and Debian (26.04's libraries or later) and a `.tar.xz` with an installer for others, for Intel and Arm. To build it you need Swift 6.2, Rust, GTK 4 and libadwaita:

```sh
scripts/linux-deps.sh           # what it builds against
scripts/install-linux.sh        # builds it, and installs it in ~/.local
```

Shortcuts use Ctrl where this page has ⌘. [docs/linux.md](docs/linux.md) has the rest.

## The app

![Glide, one of the programs that come with it](docs/console.jpg)

- **Welcome screen**, with ways into the console, the library and the debugger. Choose what opens first at its foot.
- **Cartridges**: GBA, AGB, BIN and multiboot MB files, and ELF files with their symbols and line numbers, zipped or not. **Source**: `.s` and `.asm` files, written as for GNU's assembler, are assembled and run. Open one, drop it on the window, or double-click it in the Finder.
- **Game Library** (⌘L): drag in ROMs or whole folders. They stay where they are. Covers are yours to choose. The Classics shelf is a Top 25 that lights up as you add your own.
- **States**: Quick Save ⌘S, Quick Load ⌥⌘S, four slots, or files. Games continue where you left them.
- **Saved games**: SRAM, Flash (64K and 128K) and EEPROM, told from the ROM, and the clock some cartridges have. They're kept as `.sav` files, which you can copy in and out.
- **Rewind** (⌘Z, or ⌥⌘Z for the timeline) over the last minute.
- **Controllers**: anything that works with your Mac. Or the keyboard: arrows, X is A, Z is B, A and S are L and R, Return Start, Space Select. Change them in Settings.
- Sharp, smooth or LCD display, with the console's own washed-out colours if you like, screenshots, movies, full speed.

### The BIOS

Every console has 16K of Nintendo's code in it, which can't be included here. MacGba has its own instead, written from scratch, and games run on that. If you've copied the BIOS from a console of yours, add it in Settings ▸ BIOS (or give `macgba-cli` and `macgba-mcp` `--bios FILE`), and it's used in its place, with its opening if you want it.

## The debugger (⌘D)

![The debugger, stopped at the end of a picture](docs/debugger.png)

Disassembly in ARM and Thumb, with your source lines; an editor for every kind of memory; registers, with each mode's own, the call stack and the hardware. Breakpoints on code, reads, writes, interrupts, crashes and lines of the picture, with conditions, counts, and messages instead of stopping. Step over F6, into F7, out F8, a frame F9, **back ⇧F7**, and run backwards to a breakpoint ⇧F5. Trace, profile, and change instructions as it runs.

**Video Memory** (⇧⌘D) shows the backgrounds, tiles, sprites and colours. **Hardware** shows each register written on the way down the picture, the six sound channels (click one to silence it), DMA and the timers.

Expressions work wherever an address does: `x + 4`, `w[0x03007FFC]`, `main`. Symbols come from the assembler, from ELF files, or from `.sym` and `.map` files.

**VS Code**: `Tools/vscode` is an extension that debugs in the app's window. Any editor with DAP can use `macgba-mcp --dap --attach`.

## AI agents (MCP)

MCP ▸ Connect an AI Agent… has the command for Claude Code or Codex. With `--attach` agents use the console in the window as you watch, and the Activity Log shows what they did; without it, `macgba-mcp` has a hidden one of its own. There are tools to play, look, search memory, set breakpoints, step, patch, trace and profile.

## Layout

| | |
|---|---|
| `core/` | The console, in Rust: the ARM7TDMI, the picture, DMA and timers, sound, cartridges and what they save in, the BIOS; rewind, debugger, assembler, symbols. `session.rs` puts them behind named commands |
| `ffi/` | The C interface Swift uses |
| `cli/` | `macgba-cli`: runs, inspects and measures without a window |
| `resources/programs/` | Hello, Glide and Burrow, in ARM and Thumb source |
| `Apps/GbaKit` | Swift over the C interface |
| `Apps/MacGba` | The app; its Linux interface is in `Linux/` |
| `Apps/System` | The libraries it uses on Linux |
| `Tools/GbaAgent`, `Tools/macgba-mcp` | MCP and DAP |

The core is deterministic: the same input gives the same machine to the cycle, which is what makes rewind and stepping backwards work.

## Tests

```sh
cargo test --profile quick                    # the core
swift test                                    # the agent tools (after scripts/build-core.sh)
Tests/scripts/agents.py mcp build/MacGba.app/Contents/MacOS/macgba-mcp resources/programs/Burrow.s
Tests/scripts/agents.py dap build/MacGba.app/Contents/MacOS/macgba-mcp resources/programs/Burrow.s
MACGBA_SELFTEST=FOLDER build/MacGba.app/Contents/MacOS/MacGba
scripts/build-wasm.sh && node Tests/scripts/wasm.mjs WEBSITE
```

The app's own goes through its windows, and leaves pictures and `results.txt` in the folder. It keeps its settings and files apart from yours, and needs the screen unlocked: macOS doesn’t draw windows otherwise. The last runs the included programs in the core built for browsers, with the player from the website whose folder it's given.

The core's own tests cover stepping and going back, states, breakpoints, DMA, timers and interrupts, what cartridges save in, ELF files, and a BIOS of the user's own. Two more need files that aren't included: `MACGBA_ARM7TDMI_TESTS` says where SingleStepTests' are, and `MACGBA_SUITE` where mGBA's `suite.gba` is. Without them, those two pass having done nothing.

How it does on public tests:

| | |
|---|---|
| [SingleStepTests, ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI) | 2,250,000 of 2,250,000 |
| [mGBA's suite](https://github.com/mgba-emu/suite) | 6,996 of 7,002: all but 6 of the 12 “Misc. edge cases” |
| …and its video tests, compared as pictures | 6 of 7: “Layer toggle 2” is wrong on 4 lines |
| [jsmolka's gba-tests](https://github.com/jsmolka/gba-tests) | 13 of 13 |
| [FuzzARM](https://github.com/DenSinH/FuzzARM) | 5 of 5 |
| [NanoBoyAdvance's hw-test](https://github.com/nba-emu/hw-test), those that check themselves | 10 of 13, with 4 cases wrong between the other three |

## What it doesn't do yet

- The link cable, so no games for more than one player, and no wireless adapter.
- Cartridges with a tilt or light sensor, or rumble.
- The part of the BIOS that plays music (calls 0x1A to 0x1E, 0x20 to 0x24, 0x28 and 0x29). MacGba's own does nothing for them. Most games bring their own copy, but one that relies on the console's will be silent.
- The last few clocks of timing: DMA going downwards in ROM across a 128K boundary, DMA that halts the processor, and turning an interrupt off just as it happens.

## Thanks

To the authors of the tests above, and to calc84maniac and zaydlang, who worked out what the processor's multiplier leaves in the carry flag. None of their code is in here. Licences are in `Licences/`.

MacGba is free under the GPL, version 3 or later. Game Boy Advance is a trademark of Nintendo, which has nothing to do with this.

## Licensing

This project is publicly distributed under the GNU General Public License, version 3 or later.

James Randall, as copyright holder, retains the right to distribute and license his original code under alternative terms, including incorporation into proprietary commercial products published under the Playable Things brand.

Third-party components remain subject to their respective licences. This statement does not alter the rights granted to recipients under the GNU General Public License.
