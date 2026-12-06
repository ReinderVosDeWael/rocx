// Standalone pinned LanguageTool provisioning; no editor dependency.
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { constants, createReadStream, createWriteStream } from "node:fs";
import { access, lstat, mkdir, mkdtemp, readFile, rename, rm, stat, writeFile } from "node:fs/promises";
import { Agent, request } from "node:https";
import { devNull, homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { Transform } from "node:stream";
import { pipeline } from "node:stream/promises";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const VERSION = "6.6";
const DIST_NAME = `LanguageTool-${VERSION}`;
const DOWNLOAD_URL = `https://languagetool.org/download/${DIST_NAME}.zip`;
// Upstream release checksum: https://forum.languagetool.org/t/ann-languagetool-6-6/11206
const ARCHIVE_SHA256 = "53600506b399bb5ffe1e4c8dec794fd378212f14aaf38ccef9b6f89314d11631";
const ARCHIVE_SIZE = 251_998_221;
const DOWNLOAD_TIMEOUT = 600_000;
const DOWNLOAD_IDLE = 30_000;
const MARKER = ".rocx-archive-sha256";
const JAR = "languagetool-server.jar";
const SERVICE = fileURLToPath(new URL("../services/languagetool/", import.meta.url));
const agent = new Agent();

class IdleTimeout extends Error {}

function expand(path) {
  return path === "~" || path.startsWith("~/") ? join(homedir(), path.slice(1)) : path;
}

async function isFile(path) {
  try {
    return (await stat(path)).isFile();
  } catch {
    return false;
  }
}

async function complete(dist) {
  try {
    return (await lstat(dist)).isDirectory()
      && await readFile(join(dist, MARKER), "utf8") === ARCHIVE_SHA256
      && await isFile(join(dist, JAR))
      && await isFile(join(dist, "libs", "languagetool-core.jar"));
  } catch {
    return false;
  }
}

async function exists(path) {
  try {
    await lstat(path);
    return true;
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
    return false;
  }
}

async function copyVerified(source, target, signal) {
  let size = 0;
  const digest = createHash("sha256");
  const badArchive = () => new Error("LanguageTool ZIP failed pinned size/SHA-256 verification.");
  await pipeline(source, new Transform({
    transform(chunk, _encoding, callback) {
      size += chunk.length;
      if (size > ARCHIVE_SIZE) callback(badArchive());
      else {
        digest.update(chunk);
        callback(null, chunk);
      }
    },
  }), createWriteStream(target, { flags: "wx", mode: 0o600 }), { signal });
  if (size !== ARCHIVE_SIZE || digest.digest("hex") !== ARCHIVE_SHA256) throw badArchive();
}

async function openDownload(url, signal, redirects = 5) {
  if (url.protocol !== "https:" || url.username || url.password || url.hash) {
    throw new Error("Expected a complete LanguageTool ZIP over HTTPS.");
  }
  const { incoming, req } = await new Promise((resolve, reject) => {
    const req = request(url, {
      signal, agent, headers: { "User-Agent": "Mozilla/5.0 (compatible; rocx)" },
    }, (incoming) => {
      clearTimeout(initial);
      resolve({ incoming, req });
    });
    // Include DNS/connect/TLS in the initial idle timeout.
    const initial = setTimeout(() => req.destroy(new IdleTimeout("stalled connection")), DOWNLOAD_IDLE);
    req.on("error", (error) => {
      clearTimeout(initial);
      reject(error);
    });
    req.end();
  });
  if ([301, 302, 303, 307, 308].includes(incoming.statusCode) && redirects > 0 && incoming.headers.location) {
    req.destroy();
    return openDownload(new URL(incoming.headers.location, url), signal, redirects - 1);
  }
  if (incoming.statusCode !== 200 || incoming.headers["content-range"]) {
    req.destroy();
    throw new Error("Expected a complete LanguageTool ZIP over HTTPS.");
  }
  return { incoming, req };
}

async function stageArchive(target, archive, offline, signal) {
  if (archive) {
    await copyVerified(createReadStream(expand(archive)), target, signal);
    return;
  }
  if (offline) throw new Error("No cached LanguageTool or offline ZIP; supply --archive ZIP.");
  const timeout = AbortSignal.timeout(DOWNLOAD_TIMEOUT);
  const download = AbortSignal.any([timeout, signal]);
  for (let attempt = 0; attempt < 2; attempt += 1) {
    let req;
    let stalled = false;
    try {
      const response = await openDownload(new URL(DOWNLOAD_URL), download);
      req = response.req;
      req.setTimeout(DOWNLOAD_IDLE, () => {
        stalled = true;
        req.destroy(new IdleTimeout("stalled read"));
      });
      await copyVerified(response.incoming, target, download);
      return;
    } catch (error) {
      signal.throwIfAborted();
      if (timeout.aborted) throw new Error("LanguageTool download timed out.");
      if (attempt === 0 && (stalled || error instanceof IdleTimeout)) {
        // Start from byte zero, still within the original ten-minute deadline.
        await rm(target, { force: true });
        console.error(`LanguageTool ${VERSION} download timed out; retrying once.`);
        continue;
      }
      throw new Error(`Cannot download LanguageTool ${VERSION}: ${error.message} Supply --archive ZIP to install offline.`);
    } finally {
      req?.destroy();
    }
  }
}

async function executable(name) {
  for (const dir of (process.env.PATH ?? "").split(delimiter)) {
    const candidate = resolve(dir, name);
    try {
      await access(candidate, constants.X_OK);
      if (await isFile(candidate)) return candidate;
    } catch {
      // Continue searching PATH.
    }
  }
  return null;
}

async function extract(archive, staging, signal) {
  // The only input to the extractor is the exact pinned release, copied into
  // our private staging directory. Do not unpack arbitrary operator archives.
  // Ignore ambient unzip arguments and keep extraction inside the staging dir.
  const unzip = await executable("unzip");
  if (!unzip) throw new Error("Install unzip and put it on PATH to provision LanguageTool.");
  const env = { ...process.env };
  delete env.UNZIP;
  delete env.UNZIPOPT;
  await new Promise((resolve, reject) => {
    let error;
    const child = spawn(unzip, ["-q", archive], { cwd: staging, env, signal, stdio: "ignore" });
    // Wait for close even on abort, so cleanup cannot race with extraction.
    child.on("error", (problem) => { error = problem; });
    child.on("close", (code) => {
      if (code === 0 && !error) resolve();
      else reject(error ?? new Error("Cannot extract the verified LanguageTool ZIP."));
    });
  });
}

export async function prepareLanguageTool({
  cacheDir = process.env.ROCX_LANGUAGETOOL_CACHE,
  archive = process.env.ROCX_LANGUAGETOOL_ARCHIVE,
  offline = false, signal = new AbortController().signal,
} = {}) {
  signal.throwIfAborted();
  const cacheBase = process.env.XDG_CACHE_HOME || join(homedir(), ".cache");
  const root = resolve(expand(cacheDir || join(cacheBase, "rocx", "languagetool")));
  const dist = join(root, DIST_NAME);
  if (await complete(dist)) return dist;
  if (await exists(dist)) {
    // An independent prepare may have published after our first check.
    if (await complete(dist)) return dist;
    throw new Error(`Invalid LanguageTool cache; remove ${dist} and run prepare again.`);
  }
  await mkdir(root, { mode: 0o700, recursive: true });
  const staging = await mkdtemp(join(root, ".rocx-lt-"));
  try {
    const zipped = join(staging, "upstream.zip");
    await stageArchive(zipped, archive, offline, signal);
    await extract(zipped, staging, signal);
    signal.throwIfAborted();
    const extracted = join(staging, DIST_NAME);
    await writeFile(join(extracted, MARKER), ARCHIVE_SHA256, { flag: "wx", mode: 0o600 });
    if (!(await complete(extracted))) throw new Error("LanguageTool ZIP is missing the expected runtime layout.");
    try {
      await rename(extracted, dist);
    } catch (error) {
      if (!(await complete(dist))) throw error;
    }
    return dist;
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
}

async function serveLanguageTool(port, options) {
  if (typeof process.execve !== "function") throw new Error("Serving LanguageTool requires Node.js 24+ on POSIX.");
  const java = await executable("java");
  if (!java) throw new Error("Install Java 17 or newer and put java on PATH.");
  const config = join(SERVICE, "server.properties");
  const logging = join(SERVICE, "logback.xml");
  if (!(await isFile(config)) || !(await isFile(logging))) {
    throw new Error("Missing services/languagetool server configuration.");
  }
  const dist = await prepareLanguageTool(options);
  const env = { ...process.env };
  for (const name of ["JDK_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS",
    "ROCX_AI_BASE_URL", "ROCX_AI_API_KEY", "ROCX_AI_MODEL", "ROCX_DATABASE_URL",
    "ROCX_EDITOR_SERVICES_TOKEN"]) delete env[name];
  options.signal.throwIfAborted();
  // No --public: upstream binds to loopback. This replaces the launcher, so a
  // caller can signal the JVM itself and no wrapper outlives the service.
  process.execve(java, [
    java, "-Xmx768m", "-XX:ActiveProcessorCount=2",
    "-XX:-CreateCoredumpOnCrash", `-XX:ErrorFile=${devNull}`,
    "-Djava.net.preferIPv4Stack=true", "-Dotel.sdk.disabled=true",
    `-Dlogback.configurationFile=${logging}`,
    "-cp", join(dist, JAR), "org.languagetool.server.HTTPServer",
    "--config", config, "--notLogIP", "--port", String(port),
  ], env);
}

async function main() {
  const [command, ...args] = process.argv.slice(2);
  if (command !== "prepare" && command !== "serve") {
    throw new Error("Usage: node tools/languagetool-runtime.mjs prepare|serve [--port PORT] [--cache-dir DIR] [--archive ZIP] [--offline]");
  }
  const { values } = parseArgs({ args, options: {
    "cache-dir": { type: "string" }, archive: { type: "string" }, offline: { type: "boolean" },
    ...(command === "serve" ? { port: { type: "string" } } : {}),
  } });
  const port = /^\d{1,5}$/u.test(values.port ?? "") ? Number(values.port) : 0;
  if (command === "serve" && (port < 1 || port > 65_535)) throw new Error("port must be an integer from 1 to 65535");
  const controller = new AbortController();
  let status;
  const onInt = () => { status ??= 130; controller.abort(); };
  const onTerm = () => { status ??= 143; controller.abort(); };
  process.on("SIGINT", onInt);
  process.on("SIGTERM", onTerm);
  const options = { cacheDir: values["cache-dir"], archive: values.archive, offline: values.offline, signal: controller.signal };
  try {
    if (command === "serve") await serveLanguageTool(port, options);
    else {
      const dist = await prepareLanguageTool(options);
      controller.signal.throwIfAborted();
      console.log(dist);
    }
  } catch (error) {
    if (status === undefined) throw error;
    process.exitCode = status;
  } finally {
    process.off("SIGINT", onInt);
    process.off("SIGTERM", onTerm);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    await main();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
