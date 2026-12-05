// End-to-end launcher check. Run this in a toolchain environment without Python.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const scratch = await mkdtemp(join(tmpdir(), "rocx-layout-launch-test."));
const children = [];

function launch(port) {
  const child = spawn(process.execPath, ["tools/serve_layout_demo.mjs", "--port", String(port)], {
    cwd: root, env: { ...process.env, TMPDIR: scratch }, stdio: ["ignore", "pipe", "inherit"],
  });
  children.push(child);
  const exited = once(child, "exit");
  const lines = createInterface({ input: child.stdout });
  const url = (async () => {
    for await (const line of lines) {
      const match = line.match(/^Open (http:\/\/127\.0\.0\.1:\d+\/)/u);
      if (match) return match[1];
    }
    throw new Error("Layout viewer exited before listening");
  })();
  // Some launches are intentionally unsuccessful (the port is in use).
  url.catch(() => {});
  return { child, exited, url };
}

try {
  const viewer = launch(0);
  const url = await viewer.url;
  const index = await fetch(url, { signal: AbortSignal.timeout(5_000) });
  assert.match(await index.text(), /src="\.\/main\.mjs"/u);

  async function asset(path, mime) {
    const response = await fetch(new URL(path, url), { signal: AbortSignal.timeout(5_000) });
    assert.equal(response.status, 200, path);
    assert.ok(response.headers.get("content-type").startsWith(mime), path);
    return Buffer.from(await response.arrayBuffer());
  }
  const wasm = await asset("pkg/rocx_bg.wasm", "application/wasm");
  const glue = await asset("pkg/rocx.js", "text/javascript");
  const { default: init, ExperimentalLayoutSession } = await import(`data:text/javascript;base64,${glue.toString("base64")}`);
  const exports = await init({ module_or_path: wasm });
  assert.ok(exports.memory instanceof WebAssembly.Memory);
  assert.equal(typeof ExperimentalLayoutSession, "function");
  for (const prefix of ["font", "alternate-font"]) {
    assert.ok(Object.keys(JSON.parse(await asset(`${prefix}-atlas.json`, "application/json"))).length > 0);
    assert.ok((await asset(`${prefix}.ttf`, "font/ttf")).length > 0);
  }
  assert.deepEqual(
    await asset("working-text.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    await readFile(join(root, "crates/rocx-layout/tests/fixtures/working-text.docx")),
  );

  const conflict = launch(Number(new URL(url).port));
  assert.deepEqual(await conflict.exited, [1, null]);
  assert.equal((await readdir(scratch)).length, 1, "the losing launcher must clean up staging");
  viewer.child.kill("SIGTERM");
  assert.deepEqual(await viewer.exited, [0, null]);
  assert.deepEqual(await readdir(scratch), []);
  await assert.rejects(fetch(url, { signal: AbortSignal.timeout(2_000) }));

  const restarted = launch(Number(new URL(url).port));
  assert.equal(await restarted.url, url);
  restarted.child.kill("SIGINT");
  assert.deepEqual(await restarted.exited, [0, null]);
  assert.deepEqual(await readdir(scratch), []);
  console.log("PASS: staged native atlases and Wasm, served real assets, cleaned up, and restarted");
} finally {
  for (const child of children) {
    if (child.exitCode === null && child.signalCode === null) {
      child.kill("SIGTERM");
      await once(child, "exit");
    }
  }
  await rm(scratch, { recursive: true, force: true });
}
