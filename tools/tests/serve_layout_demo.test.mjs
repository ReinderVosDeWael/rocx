import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { resolve } from "node:path";
import { tmpdir } from "node:os";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { once } from "node:events";
import { test } from "node:test";
import { stage, stageVerifiedPackage, staticServer } from "../serve_layout_demo.mjs";

const files = { "rocx.js": "export default function init() {}", "rocx_bg.wasm": "\0asm" };

function scratch(t) {
  const dir = mkdtempSync(resolve(tmpdir(), "rocx-layout-stage-test."));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const dest = resolve(dir, "demo");
  const verified = resolve(dir, "verified");
  mkdirSync(dest);
  mkdirSync(resolve(verified, "pkg"), { recursive: true });
  let sums = "";
  for (const [name, text] of Object.entries(files)) {
    writeFileSync(resolve(verified, "pkg", name), text);
    sums += `${createHash("sha256").update(text).digest("hex")}  ${name}\n`;
  }
  writeFileSync(resolve(verified, "SHA256SUMS"), sums);
  return { dest, verified };
}

function assertAssets(dest) {
  const fonts = new URL("../../crates/rocx-layout/tests/fonts/", import.meta.url);
  for (const [stem, name] of [["font", "DejaVuSans-subset.ttf"], ["alternate-font", "NotoSans-subset.ttf"]]) {
    assert.deepEqual(readFileSync(resolve(dest, `${stem}.ttf`)), readFileSync(new URL(name, fonts)));
    assert.equal(readFileSync(resolve(dest, `${stem}-atlas.json`), "utf8"), "{}");
  }
  assert.ok(readFileSync(resolve(dest, "working-text.docx")).length > 0);
  assert.ok(readFileSync(resolve(dest, "layout-worker.mjs")).length > 0);
}

test("verified staging only invokes native atlas builds, not a Wasm rebuild", async t => {
  const { dest, verified } = scratch(t);
  const calls = [];
  await stage(dest, { verified, command: (cmd, args) => { calls.push([cmd, args]); return "{}"; } });
  assert.equal(calls.length, 2);
  for (const [cmd, args] of calls) {
    assert.equal(cmd, "cargo");
    assert.ok(args.includes("font_atlas"));
  }
  assertAssets(dest);
  for (const [name, text] of Object.entries(files)) {
    assert.equal(readFileSync(resolve(dest, "pkg", name), "utf8"), text);
  }
});

for (const name of Object.keys(files)) {
  test(`verified staging rejects changed ${name}`, t => {
    const { dest, verified } = scratch(t);
    writeFileSync(resolve(verified, "pkg", name), "changed");
    assert.throws(() => stageVerifiedPackage(dest, verified), /differs from the parity build/);
  });
}

test("standalone staging builds locked native and Wasm and runs matching bindgen", async t => {
  const { dest } = scratch(t);
  const calls = [];
  await stage(dest, { command(cmd, args) {
    calls.push([cmd, args]);
    return cmd === "wasm-bindgen" ? "wasm-bindgen 0.2.130\n" : "{}";
  } });
  assert.deepEqual(calls[0], ["wasm-bindgen", ["--version"]]);
  assert.equal(calls.length, 5);
  for (const [, args] of calls.slice(1, 4)) assert.ok(args.includes("--locked"));
  assert.deepEqual(calls[3][1].slice(0, 3), ["build", "--locked", "--release"]);
  assert.ok(calls[3][1].includes("wasm32-unknown-unknown"));
  assert.deepEqual(calls[4][1].slice(0, 6), ["--target", "web", "--out-dir", resolve(dest, "pkg"), "--out-name", "rocx"]);
  assertAssets(dest);
});

test("loopback serves worker and Wasm MIME types and never lists other files", async t => {
  const { dest, verified } = scratch(t);
  await stage(dest, { verified, command: () => "{}" });
  writeFileSync(resolve(dest, "secret.txt"), "not public");
  const server = staticServer(dest).listen(0, "127.0.0.1");
  t.after(() => { server.close(); server.closeAllConnections(); });
  await once(server, "listening");
  const base = `http://127.0.0.1:${server.address().port}`;
  for (const [path, mime] of [["/", "text/html"], ["/layout-worker.mjs", "text/javascript"], ["/pkg/rocx_bg.wasm", "application/wasm"]]) {
    const reply = await fetch(base + path);
    assert.equal(reply.status, 200, path);
    assert.ok(reply.headers.get("content-type").startsWith(mime));
    assert.ok((await reply.arrayBuffer()).byteLength > 0);
  }
  const head = await fetch(base + "/working-text.docx", { method: "HEAD" });
  assert.equal(head.status, 200);
  assert.equal(await head.text(), "");
  assert.ok(Number(head.headers.get("content-length")) > 0);
  assert.equal((await fetch(base + "/", { method: "POST" })).status, 405);
  for (const path of ["/pkg/", "/secret.txt", "/%2e%2e%2fsecret.txt"]) {
    assert.equal((await fetch(base + path)).status, 404, path);
  }
});
