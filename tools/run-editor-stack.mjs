// POSIX development convenience launcher, not part of the editor artifact.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { createServer } from "node:net";
import { constants } from "node:os";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const LOOPBACK = "127.0.0.1";
const LANGUAGE_URL = "ROCX_LANGUAGETOOL_URL";
const languageLauncher = fileURLToPath(new URL("./languagetool-runtime.mjs", import.meta.url));
const servicesLauncher = fileURLToPath(new URL("./serve-editor-services.mjs", import.meta.url));

function boundSocket() {
  return new Promise((resolve, reject) => {
    const socket = createServer();
    socket.once("error", reject);
    socket.listen(0, LOOPBACK, () => resolve(socket));
  });
}

async function freePort(...excluded) {
  const held = [];
  try {
    for (;;) {
      const socket = await boundSocket();
      held.push(socket);
      const port = socket.address().port;
      if (!excluded.includes(port)) return port;
    }
  } finally {
    for (const socket of held) socket.close();
  }
}

function start(command, args, env) {
  const child = spawn(command, args, { env, detached: true, stdio: "inherit" });
  const done = new Promise((resolve) => {
    child.once("exit", (code, signal) => resolve(code ?? (128 + constants.signals[signal])));
    // Do not print nested spawn errors which can contain arguments/env values.
    child.once("error", () => resolve(1));
  });
  return { child, done };
}

function signalGroup({ child }, signal) {
  if (child.pid === undefined) return false;
  try {
    process.kill(-child.pid, signal);
    return true;
  } catch (error) {
    if (error.code !== "ESRCH") throw error;
    return false;
  }
}

async function stopChildren(children, signal) {
  let pending = children.filter((child) => signalGroup(child, signal));
  const deadline = performance.now() + 3_000;
  while (pending.length) {
    pending = pending.filter((child) => signalGroup(child, 0));
    if (performance.now() >= deadline) {
      for (const child of pending) signalGroup(child, "SIGKILL");
      break;
    }
    if (pending.length) await delay(50);
  }
  await Promise.all(children.map(({ done }) => done));
}

async function supervise(editorPort, languagePort, withServices, [command, ...args], env) {
  const children = new Set();
  let stopSignal;
  let requestStop;
  const stopping = new Promise((resolve) => { requestStop = resolve; });
  function onSignal(signal) {
    stopSignal ??= signal;
    requestStop();
  }
  process.on("SIGINT", onSignal);
  process.on("SIGTERM", onSignal);

  let result = 1;
  try {
    if (env[LANGUAGE_URL]) {
      console.log(`LanguageTool: using ${LANGUAGE_URL} override (not managed or probed).`);
    } else {
      try {
        const port = languagePort || await freePort(editorPort);
        if (!stopSignal) {
          env[LANGUAGE_URL] = `http://${LOOPBACK}:${port}`;
          console.log(`LanguageTool: starting local service at ${env[LANGUAGE_URL]}.`);
          const languageEnv = { ...env };
          for (const name of ["ROCX_AI_BASE_URL", "ROCX_AI_API_KEY", "ROCX_AI_MODEL", "ROCX_DATABASE_URL",
            "ROCX_EDITOR_SERVICES_TOKEN"]) delete languageEnv[name];
          const language = start(process.execPath, [languageLauncher, "serve", "--port", String(port)], languageEnv);
          children.add(language);
          language.done.then((code) => {
            if (!stopSignal) {
              console.error(`LanguageTool: local service exited (status ${code}); editing remains available.`);
              // Keep the group registered for shutdown even if its leader goes away.
              signalGroup(language, "SIGTERM");
            }
          });
        }
      } catch {
        console.error("LanguageTool: could not start; editing is still available.");
      }
    }

    if (!stopSignal && withServices && !env.ROCX_EDITOR_SERVICES_URL) {
      const localLanguagePort = /^http:\/\/127\.0\.0\.1:(\d+)\/?$/u.exec(env[LANGUAGE_URL])?.[1];
      const localPort = await freePort(editorPort, Number(localLanguagePort));
      if (!stopSignal) {
        const token = randomBytes(32).toString("hex");
        env.ROCX_EDITOR_SERVICES_URL = `http://${LOOPBACK}:${localPort}`;
        env.ROCX_EDITOR_SERVICES_TOKEN = token;
        const adapterEnv = { ...env };
        delete adapterEnv.ROCX_DATABASE_URL;
        const adapter = start(process.execPath, [servicesLauncher, "--port", String(localPort)], adapterEnv);
        children.add(adapter);
        adapter.done.then((code) => {
          if (!stopSignal) console.error(`Editor services: exited (status ${code}); editing remains available.`);
        });
      }
    }
    if (!stopSignal) {
      console.log(`Editor: starting on ${LOOPBACK}:${editorPort || "auto"}; the server will print its URL when listening.`);
      const editor = start(command, [...args, "--port", String(editorPort)], env);
      children.add(editor);
      const code = await Promise.race([editor.done, stopping]);
      if (code !== undefined) {
        result = code;
        if (code !== 0) console.error(`Editor: exited (status ${code}).`);
      }
    }
  } finally {
    try {
      await stopChildren([...children], stopSignal ?? "SIGTERM");
    } finally {
      process.off("SIGINT", onSignal);
      process.off("SIGTERM", onSignal);
    }
  }
  return stopSignal ? 128 + constants.signals[stopSignal] : result;
}

function port(value, option) {
  if (!/^\d{1,5}$/u.test(value) || Number(value) > 65_535) throw new Error(`${option} must be between 0 and 65535`);
  return Number(value);
}

async function main(args) {
  if (process.platform === "win32") throw new Error("The editor stack launcher requires POSIX.");
  const separator = args.indexOf("--");
  if (separator < 0 || separator === args.length - 1) {
    throw new Error("Usage: node tools/run-editor-stack.mjs [--port PORT] [--languagetool-port PORT] [--editor-services] -- EDITOR [ARGS...]");
  }
  const { values } = parseArgs({ args: args.slice(0, separator), options: {
    port: { type: "string", default: "8000" },
    "languagetool-port": { type: "string", default: "0" },
    "editor-services": { type: "boolean" },
  } });
  const editor = port(values.port, "--port");
  const language = port(values["languagetool-port"], "--languagetool-port");
  const env = { ...process.env };
  if (!env[LANGUAGE_URL] && editor && editor === language) throw new Error("--port and --languagetool-port must differ");
  return supervise(editor, language, values["editor-services"], args.slice(separator + 1), env);
}

try {
  process.exitCode = await main(process.argv.slice(2));
} catch (error) {
  console.error(`Editor stack: ${error.message}`);
  process.exitCode = 1;
}
