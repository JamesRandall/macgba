# MacGba: Game Boy Advance debugger

Debug Game Boy Advance programs from VS Code, running in [MacGba](../../README.md)'s window.

Press F5 in some ARM or Thumb source, or with a configuration like this in `launch.json`:

```json
{ "type": "macgba", "request": "launch", "name": "Run", "program": "${workspaceFolder}/main.s" }
```

MacGba assembles `.s` and `.asm` files itself, written as for GNU's assembler. If you build with something else, make `program` the ROM and `symbols` the `.elf` it was made from: built with `-g`, that has your source lines, C's as well. (An `.elf` can be the `program` too, and one beside the ROM with the same name is found by itself.) `"request": "attach"` joins whatever's running in the window.

There are breakpoints on lines, functions, instructions and data, with conditions, counts and log messages; stepping back and running backwards, over the last minute; registers (which you can change), memory and disassembly.

To install it from here: `npx @vscode/vsce package` in this folder, then *Install from VSIX…* in VS Code.
