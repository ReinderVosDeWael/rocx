import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, mkdir, readdir, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

const tools = fileURLToPath(new URL("../", import.meta.url));
const token = "a-private-test-token-01234567890123456789";
const checksum = "53600506b399bb5ffe1e4c8dec794fd378212f14aaf38ccef9b6f89314d11631";

async function scratch(t) {
  const root = await mkdtemp(join(tmpdir(), "rocx-services-test-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  return root;
}

function launch(t, script, args, env = {}) {
  const child = spawn(process.execPath, [join(tools, script), ...args], {
    env: { PATH: process.env.PATH, ...env }, stdio: ["ignore", "pipe", "pipe"],
  });
  const output = new Set();
  const lines = createInterface({ input: child.stdout });
  lines.on("line", (line) => output.add(line));
  let errors = "";
  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (data) => { errors += data; });
  const exited = once(child, "close");
  t.after(async () => { child.kill(); await exited; });
  return {
    child, exited, errors: () => errors, output,
    awaitLine(match) {
      const existing = [...output].find((line) => match.test(line));
      if (existing) return Promise.resolve(existing);
      return new Promise((resolve, reject) => {
        function onLine(line) {
          if (match.test(line)) {
            lines.off("line", onLine);
            resolve(line);
          }
        }
        lines.on("line", onLine);
        exited.then(() => {
          lines.off("line", onLine);
          reject(new Error(`Exited without ${match}: ${errors}`));
        });
      });
    },
  };
}

test("standalone preparation does not install a bad archive or use the network offline", { timeout: 5_000 }, async (t) => {
  const root = await scratch(t);
  const cache = join(root, "cache");
  const archive = join(root, "fake.zip");
  await writeFile(archive, "This is not LanguageTool.");
  const invalid = launch(t, "languagetool-runtime.mjs", ["prepare", "--cache-dir", cache, "--offline", "--archive", archive]);
  assert.deepEqual(await invalid.exited, [1, null]);
  assert.match(invalid.errors(), /pinned size\/SHA-256/);
  assert.deepEqual(await readdir(cache), []);
  const offline = launch(t, "languagetool-runtime.mjs", ["prepare", "--offline"], { ROCX_LANGUAGETOOL_CACHE: cache });
  assert.deepEqual(await offline.exited, [1, null]);
  assert.match(offline.errors(), /No cached LanguageTool or offline ZIP/);
  assert.deepEqual(await readdir(cache), []);
});

test("provisioning retries a stalled partial HTTPS response once under the same deadline", { timeout: 5_000 }, async (t) => {
  const root = await scratch(t);
  const mock = join(root, "mock.mjs");
  await writeFile(mock, `
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import https from "node:https";
import { syncBuiltinESMExports } from "node:module";
import { PassThrough } from "node:stream";
let attempts = 0;
let initialDeadline;
https.request = (url, { signal, headers }, onResponse) => {
  attempts += 1;
  assert.equal(url.href, "https://languagetool.org/download/LanguageTool-6.6.zip");
  assert.equal(headers.Range, undefined);
  if (attempts === 1) initialDeadline = signal;
  else assert.equal(signal, initialDeadline);
  const req = new EventEmitter();
  const body = new PassThrough();
  body.statusCode = 200;
  body.headers = {};
  req.end = () => queueMicrotask(() => onResponse(body));
  req.destroy = (error) => body.destroy(error);
  req.setTimeout = (ms, onTimeout) => {
    assert.equal(ms, 30_000);
    if (attempts === 1) {
      body.write("first partial chunk");
      setTimeout(onTimeout, 25);
    } else body.end("second response is not the pinned archive");
  };
  return req;
};
syncBuiltinESMExports();
process.on("exit", () => console.error("downloads:", attempts));
`);
  const cache = join(root, "cache");
  const attempt = launch(t, "languagetool-runtime.mjs", ["prepare", "--cache-dir", cache], {
    NODE_OPTIONS: `--import=${mock}`,
  });
  assert.deepEqual(await attempt.exited, [1, null]);
  assert.match(attempt.errors(), /timed out; retrying once/);
  assert.match(attempt.errors(), /pinned size\/SHA-256/);
  assert.match(attempt.errors(), /downloads: 2/);
  assert.deepEqual(await readdir(cache), []);
});

test("serve reuses the offline cache, drops unsafe environment, and replaces the launcher", {
  timeout: 5_000, skip: typeof process.execve !== "function",
}, async (t) => {
  const root = await scratch(t);
  const cache = join(root, "cache");
  const dist = join(cache, "LanguageTool-6.6");
  await mkdir(join(dist, "libs"), { recursive: true });
  await writeFile(join(dist, ".rocx-archive-sha256"), checksum);
  await writeFile(join(dist, "languagetool-server.jar"), "");
  await writeFile(join(dist, "libs", "languagetool-core.jar"), "");
  // The fake Java executable records its process ID and process environment.
  await writeFile(join(root, "java"), `#!${process.execPath}
console.log(JSON.stringify({ pid: process.pid, args: process.argv.slice(2), secrets:
Object.keys(process.env).filter((name) => /^(?:JDK_JAVA_OPTIONS|JAVA_TOOL_OPTIONS|_JAVA_OPTIONS|ROCX_AI_API_KEY|ROCX_DATABASE_URL)$/.test(name)) }));
`, { mode: 0o700 });
  const server = launch(t, "languagetool-runtime.mjs", ["serve", "--port", "9123", "--offline"], {
    PATH: `${root}:${process.env.PATH}`, ROCX_LANGUAGETOOL_CACHE: cache,
    JDK_JAVA_OPTIONS: "private", JAVA_TOOL_OPTIONS: "private", _JAVA_OPTIONS: "private",
    ROCX_AI_API_KEY: "private", ROCX_DATABASE_URL: "private",
  });
  const data = JSON.parse(await server.awaitLine(/^\{/u));
  assert.deepEqual(await server.exited, [0, null]);
  assert.equal(data.pid, server.child.pid);
  assert.deepEqual(data.secrets, []);
  assert.ok(data.args.includes(join(dist, "languagetool-server.jar")));
  assert.ok(data.args.includes("-Djava.net.preferIPv4Stack=true"));
  assert.ok(data.args.includes("--notLogIP"));
  assert.ok(!data.args.includes("--public"));
  assert.deepEqual(data.args.slice(-2), ["--port", "9123"]);
});

test("loopback bridge authenticates before processing strict JSON and has no document routes", { timeout: 5_000 }, async (t) => {
  let checks = 0;
  const language = createServer((_req, res) => {
    checks += 1;
    res.end(JSON.stringify({ language: { code: "en-US" }, matches: [] }));
  });
  language.listen(0, "127.0.0.1");
  await once(language, "listening");
  t.after(() => language.close());
  const bridge = launch(t, "serve-editor-services.mjs", [], {
    ROCX_EDITOR_SERVICES_TOKEN: token, ROCX_LANGUAGETOOL_URL: `http://127.0.0.1:${language.address().port}`,
  });
  const url = (await bridge.awaitLine(/^Editor services listening at /u)).split(" ").at(-1);
  const headers = { Authorization: `Bearer ${token}`, "Content-Type": "application/json" };
  const post = (path, body, overrides = {}) => fetch(url + path, { method: "POST", headers, body, ...overrides });
  let response = await fetch(`${url}/api/rewrite/status`, { headers });
  assert.deepEqual(await response.json(), { mode: "example" });
  response = await post("/api/rewrite", '{"text":"in order to","instruction":"ignored"}');
  assert.deepEqual(await response.json(), { mode: "example", replacement: "to" });
  response = await post("/api/rewrite", '{"t\\u0065xt":"one","text":"two","instruction":"ignored"}');
  assert.equal(response.status, 400);
  response = await post("/api/rewrite", '{"text":"one","instruction":"ignored","file":"private"}');
  assert.equal(response.status, 400);
  response = await post("/api/rewrite", '{"text":"one","instruction":"ignored"}'.padEnd(112 * 1024 + 1, " "));
  assert.equal(response.status, 413);
  response = await post("/api/core/open", '{}');
  assert.equal(response.status, 404);
  const proofread = '{"text":"only this passage","language":"en-US"}';
  response = await post("/api/language/check", proofread, { headers: { ...headers, Origin: "http://example.test" } });
  assert.equal(response.status, 403);
  response = await post("/api/language/check", proofread, { headers: {} });
  assert.equal(response.status, 403);
  response = await post("/api/language/check?text=private", proofread);
  assert.equal(response.status, 404);
  assert.equal(checks, 0);
  response = await post("/api/language/check", proofread);
  assert.deepEqual(await response.json(), { matches: [], language: "en-US" });
  assert.equal(checks, 1);
});

test("development stack leaves an external LanguageTool alone and manages its optional bridge", { timeout: 8_000 }, async (t) => {
  const root = await scratch(t);
  const editor = join(root, "editor.mjs");
  await writeFile(editor, `
const { ROCX_LANGUAGETOOL_URL, ROCX_EDITOR_SERVICES_URL, ROCX_EDITOR_SERVICES_TOKEN } = process.env;
console.log(JSON.stringify({ argv: process.argv.slice(2), ROCX_LANGUAGETOOL_URL, ROCX_EDITOR_SERVICES_URL,
  hasToken: /^[0-9a-f]{64}$/.test(ROCX_EDITOR_SERVICES_TOKEN) }));
process.on("SIGTERM", () => { console.log("Editor got SIGTERM"); process.exit(); });
setInterval(() => {}, 20);
`);
  const supervisor = launch(t, "run-editor-stack.mjs",
    ["--port", "0", "--editor-services", "--", process.execPath, editor, "--assets", dirname(editor)],
    { ROCX_LANGUAGETOOL_URL: "http://private-language.invalid:8081" });
  const data = JSON.parse(await supervisor.awaitLine(/^\{/u));
  const bridgeLine = await supervisor.awaitLine(/^Editor services listening at /u);
  assert.deepEqual(data.argv, ["--assets", root, "--port", "0"]);
  assert.equal(data.ROCX_LANGUAGETOOL_URL, "http://private-language.invalid:8081");
  assert.equal(data.ROCX_EDITOR_SERVICES_URL, bridgeLine.split(" ").at(-1));
  assert.ok(data.hasToken);
  assert.ok([...supervisor.output].some((line) => line.includes("not managed or probed")));
  assert.ok(![...supervisor.output].some((line) => line.includes("starting local service")));
  supervisor.child.kill("SIGTERM");
  assert.deepEqual(await supervisor.exited, [143, null]);
  assert.ok(supervisor.output.has("Editor got SIGTERM"));
  await assert.rejects(fetch(`${data.ROCX_EDITOR_SERVICES_URL}/api/rewrite/status`));
});

test("development stack keeps the editor alive after local LanguageTool startup fails", { timeout: 8_000 }, async (t) => {
  const root = await scratch(t);
  const editor = join(root, "editor.mjs");
  await writeFile(editor, `
console.log("EDITOR " + process.env.ROCX_LANGUAGETOOL_URL);
setTimeout(() => process.exit(7), 450);
`);
  const supervisor = launch(t, "run-editor-stack.mjs", ["--port", "0", "--", process.execPath, editor], {
    PATH: root, ROCX_LANGUAGETOOL_CACHE: root,
  });
  assert.match(await supervisor.awaitLine(/^EDITOR /u), /http:\/\/127\.0\.0\.1:\d+/u);
  assert.deepEqual(await supervisor.exited, [7, null]);
  assert.match(supervisor.errors(), /local service exited.*editing remains available/u);
});
