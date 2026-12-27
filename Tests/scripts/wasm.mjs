#!/usr/bin/env node
// The core as browsers have it, without a browser. Every program that comes
// with MacGba starts, draws, makes a sound, and does the same again from a
// saved state.
//
//   scripts/build-wasm.sh
//   Tests/scripts/wasm.mjs WEBSITE     the website's folder: its player's core.js is what's used
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const website = process.argv[2];
if (!website) {
  console.error("wasm.mjs: it needs the website’s folder.");
  process.exit(2);
}
const { Core } = await import(pathToFileURL(path.resolve(website, "src/player/core.js")));
const root = path.resolve(import.meta.dirname, "../..");
const module = new WebAssembly.Module(fs.readFileSync(path.join(root, "build/wasm/gba.wasm")));
const programs = path.join(root, "resources/programs");
const hash = (h, data) => h.update(data);

for (const file of fs.readdirSync(programs).filter((f) => f.endsWith(".s"))) {
  const core = await Core.load(module, "gba_");
  for (const f of fs.readdirSync(programs, { recursive: true })) {
    const p = path.join(programs, f);
    if (fs.statSync(p).isFile()) core.files.put("programs/" + f.split(path.sep).join("/"), new Uint8Array(fs.readFileSync(p)));
  }
  const s = core.create((error) => core.with(JSON.stringify({ path: "/programs/" + file }), (d) => core.call("new", d, error)));
  core.command(s, "options", { rewind: false });
  const picture = () => {
    const at = core.call("frame", s, core.scratch, core.scratch + 4, core.scratch + 8);
    const [w, h] = [core.view.getUint32(core.scratch, true), core.view.getUint32(core.scratch + 4, true)];
    return { w, h, pixels: core.bytes(at, w * h * 4).slice() };
  };
  // Runs for so many frames, and sums up everything seen and heard.
  let loudest = 0;
  const run = (frames, buttons = 0) => {
    const all = crypto.createHash("sha256");
    for (let i = 0; i < frames; i++) {
      core.call("input", s, buttons);
      while (core.call("run", s, 1_000_000n) !== 1);
      const n = core.call("audio", s, core.sound, 32768);
      const sound = core.bytes(core.sound, n * 2).slice();
      for (const v of new Int16Array(sound.buffer)) loudest = Math.max(loudest, Math.abs(v));
      hash(all, sound);
      hash(all, picture().pixels);
    }
    return all.digest("hex");
  };
  run(300);
  const { w, h, pixels } = picture();
  assert.deepEqual([w, h], [240, 160]);
  assert.ok(new Set(new Uint32Array(pixels.buffer)).size > 4, `${file} draws something`);
  assert.ok(loudest > 1000, `${file} makes a sound`);
  const state = core.saveState(s);
  const once = run(120, 0x21);
  core.loadState(s, state);
  assert.equal(run(120, 0x21), once, `${file} does the same again from a saved state`);
  assert.ok(!core.call("crashed", s), `${file} hasn’t gone wrong`);
  core.call("free", s);
  console.log(`ok  ${file}: ${w} x ${h}, sound up to ${loudest}, and the same again from a saved state`);
}
