import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync,
  readdirSync, rmSync, writeFileSync,
} from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const EXPERIMENT = join(ROOT, "javascript/experimental-layout");
const TESTS = join(ROOT, "crates/rocx-layout/tests");
const BINDGEN = "0.2.130";
const ASSETS = [
  "index.html", "style.css", "main.mjs", "layout-worker.mjs",
  "page-presentation.mjs", "editor-keys.mjs", "source-selection.mjs",
];
const FONTS = [
  ["font", "DejaVuSans-subset.ttf", "ac6e1cd9abc68c06cd7a56ea128d79b55fc0af4bc0be247b9f3737bf01ee11e4", "LICENSE.txt"],
  ["alternate-font", "NotoSans-subset.ttf", "0afd785d3eb73a66dcd69e9c9fa64426705d07b4812d6945aa60731812c5c208", "LICENSE-NotoSans.txt"],
];
const FIXTURES = [
  "working-text.docx", "physical-font-sizes.docx", "physical-next-page-sections.docx",
  "physical-equal-columns-separator.docx", "physical-direct-faces-alt.docx",
  "physical-inherited-faces.docx", "physical-default-page-stories.docx",
  "physical-decimal-lists.docx", "physical-fixed-grid-table.docx",
  "physical-horizontal-table-span.docx", "physical-repeated-table-headers.docx",
  "physical-vertical-table-merge.docx", "physical-minimum-table-row-height.docx",
  "physical-exact-table-row-height.docx", "physical-exact-table-row-height-clip.docx",
  "physical-table-row-fragments.docx", "physical-direct-run-colors.docx",
  "physical-direct-hyperlink.docx", "physical-variant-story-links-linked.docx",
  "physical-hyperlink-picture-linked.docx", "physical-bookmark-link.docx",
  "physical-inline-png.docx", "physical-inline-jpeg.docx", "physical-minimum-line-spacing.docx",
  "physical-direct-underlines.docx", "physical-direct-left-tabs.docx",
  "physical-stored-simple-field.docx", "physical-stored-complex-field.docx",
  "physical-final-text-revisions.docx", "physical-inline-plain-text-control.docx",
  "physical-direct-footnote.docx", "physical-direct-footnote-long.docx",
  "physical-multiple-footnotes.docx", "physical-roman-lists.docx",
  "physical-letter-lists.docx", "physical-two-level-lists.docx",
  "physical-variant-page-stories.docx", "physical-odd-page-section.docx",
  "physical-page-borders.docx",
];
const PACKAGE_FILES = ["rocx.js", "rocx_bg.wasm"];
const OPTIONAL_PACKAGE_FILES = ["rocx.d.ts", "rocx_bg.wasm.d.ts"];
const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".ttf": "font/ttf",
  ".docx": "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  ".txt": "text/plain; charset=utf-8",
};

function digest(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

function run(command, args, { capture = false, signal } = {}) {
  return new Promise((done, reject) => {
    signal?.throwIfAborted();
    const detached = process.platform !== "win32";
    const child = spawn(command, args, {
      cwd: ROOT, detached, stdio: ["ignore", capture ? "pipe" : "inherit", "inherit"],
    });
    // Atlas JSON and bindgen's version are captured; build logs stream instead.
    const chunks = [];
    child.stdout?.on("data", chunk => chunks.push(chunk));
    const stop = () => {
      if (!child.pid) return;
      try {
        if (detached) process.kill(-child.pid, "SIGTERM");
        else child.kill("SIGTERM");
      } catch (error) {
        if (error.code !== "ESRCH") throw error;
      }
    };
    signal?.addEventListener("abort", stop, { once: true });
    let failure;
    child.once("error", error => { failure = error; });
    child.once("close", (code, stoppedBy) => {
      signal?.removeEventListener("abort", stop);
      if (signal?.aborted) reject(signal.reason);
      else if (failure) reject(failure);
      else if (code !== 0) reject(new Error(`${command} exited with ${stoppedBy ?? code}`));
      else done(capture ? Buffer.concat(chunks) : undefined);
    });
  });
}

async function bindgenCommand(target, command) {
  const local = join(target, "release", process.platform === "win32" ? "wasm-bindgen.exe" : "wasm-bindgen");
  for (const candidate of ["wasm-bindgen", local]) {
    try {
      const version = await command(candidate, ["--version"], { capture: true });
      if (version.toString().trim() === `wasm-bindgen ${BINDGEN}`) {
        return candidate;
      }
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
  }
  throw new Error(`Install the matching CLI: cargo install wasm-bindgen-cli --version ${BINDGEN} --locked`);
}

export function stageVerifiedPackage(dest, verified) {
  const source = join(verified, "pkg");
  const files = new Map(PACKAGE_FILES.map(name => [name, readFileSync(join(source, name))]));
  const sums = [...files].map(([name, bytes]) => `${digest(bytes)}  ${name}\n`).join("");
  if (sums !== readFileSync(join(verified, "SHA256SUMS"), "ascii")) {
    throw new Error("Staged layout package differs from the parity build");
  }
  const pkg = join(dest, "pkg");
  mkdirSync(pkg);
  // Write the exact bytes we verified, not a second read of mutable inputs.
  for (const [name, bytes] of files) writeFileSync(join(pkg, name), bytes);
  for (const name of OPTIONAL_PACKAGE_FILES) {
    const path = join(source, name);
    if (existsSync(path)) copyFileSync(path, join(pkg, name));
  }
  console.log("Staged layout JS and Wasm match the parity build SHA-256 digests.");
}

export async function stage(dest, {
  verified, signal, command = (bin, args, options) => run(bin, args, { ...options, signal }),
  target = resolve(ROOT, process.env.CARGO_TARGET_DIR ?? "target"),
} = {}) {
  if (readdirSync(dest).length !== 0) throw new Error("The staging directory must be empty");
  const cli = verified ? undefined : await bindgenCommand(target, command);
  for (const name of ASSETS) copyFileSync(join(EXPERIMENT, "demo", name), join(dest, name));
  for (const [prefix, name, expected, license] of FONTS) {
    const bytes = readFileSync(join(TESTS, "fonts", name));
    if (digest(bytes) !== expected) throw new Error(`Pinned layout fixture font checksum differs: ${name}`);
    const font = join(dest, `${prefix}.ttf`);
    writeFileSync(font, bytes);
    copyFileSync(join(TESTS, "fonts", license), join(dest, `${prefix.toUpperCase()}-LICENSE.txt`));
    const atlas = await command("cargo", [
      "run", "--locked", "--quiet", "--target-dir", target, "-p", "rocx-layout",
      "--example", "font_atlas", "--", font,
    ], { capture: true });
    writeFileSync(join(dest, `${prefix}-atlas.json`), atlas);
  }
  for (const name of FIXTURES) copyFileSync(join(TESTS, "fixtures", name), join(dest, name));
  if (verified) {
    stageVerifiedPackage(dest, verified);
    return;
  }
  await command("cargo", [
    "build", "--locked", "--release", "--manifest-path", join(EXPERIMENT, "Cargo.toml"),
    "--target", "wasm32-unknown-unknown", "--target-dir", target,
  ]);
  await command(cli, [
    "--target", "web", "--out-dir", join(dest, "pkg"), "--out-name", "rocx",
    join(target, "wasm32-unknown-unknown/release/rocx_js_experimental_layout.wasm"),
  ]);
}

export function staticServer(dest) {
  // Neither a directory index nor arbitrary checkout files should be served.
  const publicFiles = new Set([
    ...ASSETS, ...FIXTURES, ...PACKAGE_FILES.map(name => `pkg/${name}`),
    ...FONTS.flatMap(([prefix]) => [`${prefix}.ttf`, `${prefix}-atlas.json`, `${prefix.toUpperCase()}-LICENSE.txt`]),
  ]);
  return createServer((request, response) => {
    const pathname = request.url?.split("?", 1)[0];
    const name = pathname === "/" ? "index.html" : pathname?.slice(1);
    if (!["GET", "HEAD"].includes(request.method)) {
      response.writeHead(405, { Allow: "GET, HEAD" }).end();
    } else if (!pathname?.startsWith("/") || !publicFiles.has(name)) {
      response.writeHead(404).end();
    } else {
      try {
        const bytes = readFileSync(join(dest, name));
        response.writeHead(200, { "Content-Type": MIME[extname(name)], "Content-Length": bytes.length });
        response.end(request.method === "HEAD" ? undefined : bytes);
      } catch (error) {
        response.writeHead(error.code === "ENOENT" ? 404 : 500).end();
      }
    }
  });
}

async function main() {
  const { values } = parseArgs({
    options: {
      port: { type: "string", default: "8000" },
      check: { type: "boolean" },
      stage: { type: "string" },
      "verified-package": { type: "string" },
      help: { type: "boolean", short: "h" },
    },
  });
  if (values.help) {
    console.log("Usage: node tools/serve_layout_demo.mjs [--port 8000 | --check | --stage EMPTY_DIR] [--verified-package DIR]");
    return;
  }
  if (values.check && values.stage !== undefined) throw new Error("--check and --stage are mutually exclusive");
  const port = Number(values.port);
  if (!/^\d+$/.test(values.port) || port > 65535) throw new Error("--port must be between 0 and 65535");
  const dest = values.stage === undefined ? mkdtempSync(join(tmpdir(), "rocx-layout-demo.")) : resolve(values.stage);
  const controller = new AbortController();
  let server;
  const stop = () => {
    controller.abort();
    server?.close();
    server?.closeAllConnections();
  };
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
  try {
    await stage(dest, { verified: values["verified-package"], signal: controller.signal });
    if (values.check || values.stage !== undefined) {
      console.log("Layout demo staged successfully.");
      return;
    }
    server = staticServer(dest);
    await new Promise((done, reject) => {
      server.once("error", reject);
      server.once("close", done);
      server.listen({ port, host: "127.0.0.1", signal: controller.signal }, () => {
        console.log(`Open http://127.0.0.1:${server.address().port}/ (Ctrl-C to stop)`);
      });
    });
  } catch (error) {
    if (!controller.signal.aborted) throw error;
  } finally {
    process.off("SIGINT", stop);
    process.off("SIGTERM", stop);
    if (values.stage === undefined) rmSync(dest, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    await main();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
