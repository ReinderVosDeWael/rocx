// Check the packaged process tree, not the checkout's developer launcher.
// Pass the absolute path or path to the unpacked start-editor (or a container's copy).
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";

if (process.argv.length !== 3) throw new Error("Usage: node tools/smoke_editor_entrypoint.mjs PATH/TO/start-editor");
const entrypoint = resolve(process.argv[2]);
const assets = join(dirname(entrypoint), "javascript/editor-demo/dist");
const env = { ...process.env, ROCX_LANGUAGETOOL_URL: "http://127.0.0.1:1" };
for (const name of [
  "ROCX_DATABASE_URL", "ROCX_AI_BASE_URL", "ROCX_AI_MODEL", "ROCX_AI_API_KEY",
  "ROCX_EDITOR_SERVICES_URL", "ROCX_EDITOR_SERVICES_TOKEN",
]) delete env[name];

const children = [];

function launch(port) {
  const child = spawn(entrypoint, ["--port", String(port)], { cwd: tmpdir(), env, stdio: ["ignore", "pipe", "inherit"] });
  const exited = once(child, "exit");
  const lines = createInterface({ input: child.stdout });
  const ready = (async () => {
    let editor, bridge;
    for await (const line of lines) {
      editor ??= line.match(/^Open (http:\/\/127\.0\.0\.1:\d+)\//u)?.[1];
      bridge ??= line.match(/^Editor services listening at (http:\/\/127\.0\.0\.1:\d+)$/u)?.[1];
      if (editor && bridge) return { editor, bridge };
    }
    throw new Error("Packaged editor or local bridge failed to start");
  })();
  ready.catch(() => {});
  children.push({ child, exited });
  return { child, exited, ready };
}

async function offline(base) {
  // No auth token is needed to check whether the listener is still reachable.
  await assert.rejects(fetch(base, { signal: AbortSignal.timeout(2_000) }));
}

try {
  const first = launch(0);
  const { editor, bridge } = await first.ready;
  const page = await fetch(editor, { signal: AbortSignal.timeout(5_000) });
  assert.equal(page.status, 200);
  assert.equal(page.headers.get("content-type")?.split(";")[0], "text/html");
  assert.deepEqual(Buffer.from(await page.arrayBuffer()), await readFile(join(assets, "index.html")));
  // The bridge is running, but cannot be called without the generated token.
  assert.equal((await fetch(`${bridge}/api/rewrite/status`, { signal: AbortSignal.timeout(5_000) })).status, 403);

  const port = Number(new URL(editor).port);
  const conflict = launch(port);
  assert.deepEqual(await conflict.exited, [1, null]);

  first.child.kill("SIGTERM");
  assert.deepEqual(await first.exited, [143, null]);
  await Promise.all([offline(editor), offline(bridge)]);

  const restarted = launch(port);
  const recovered = await restarted.ready;
  assert.equal(recovered.editor, editor);
  restarted.child.kill("SIGINT");
  assert.deepEqual(await restarted.exited, [130, null]);
  await Promise.all([offline(editor), offline(recovered.bridge)]);
  console.log("PASS: unpacked editor and bridge serve loopback, reject a busy port, shut down and restart");
} finally {
  for (const { child, exited } of children) {
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGTERM");
    await exited;
  }
}
