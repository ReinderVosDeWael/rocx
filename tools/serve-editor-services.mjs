// Optional, loopback-only HTTP bridge to the text adapters for a native host.
// Never expose this bridge to the browser or attach database/session state.
import { timingSafeEqual } from "node:crypto";
import { createServer } from "node:http";
import { parseArgs } from "node:util";
import {
  createProofreadService, createRewriteService, PROOFREAD_MAX_BODY, REWRITE_MAX_BODY, ServiceError,
} from "./editor-services.mjs";

function matchesBearer(header, expected) {
  if (typeof header !== "string" || header.length !== expected.length) return false;
  const actual = Buffer.from(header);
  return actual.length === expected.length && timingSafeEqual(actual, expected);
}

const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
// The only accepted body grammar is a flat object of string fields. Preserve
// duplicate rejection, even if keys have different JSON escape spellings.
function flatStrings(body) {
  const text = decoder.decode(body);
  const token = /[ \t\r\n]*(?:(?<string>"(?:[^"\\\x00-\x1f]|\\(?:["\\/bfnrt]|u[0-9a-fA-F]{4}))*")|(?<punctuation>[{}:,]))[ \t\r\n]*/yu;
  let position = 0;
  function next() {
    token.lastIndex = position;
    const match = token.exec(text);
    if (!match) throw new Error();
    position = token.lastIndex;
    return match.groups;
  }
  if (next().punctuation !== "{") throw new Error();
  const fields = Object.create(null);
  let field = next();
  if (field.punctuation !== "}") {
    for (;;) {
      if (!field.string || next().punctuation !== ":") throw new Error();
      const name = JSON.parse(field.string);
      const value = next().string;
      if (!value || Object.hasOwn(fields, name)) throw new Error();
      fields[name] = JSON.parse(value);
      const separator = next().punctuation;
      if (separator === "}") break;
      if (separator !== ",") throw new Error();
      field = next();
    }
  }
  if (position !== text.length) throw new Error();
  return fields;
}

async function readPayload(req, max) {
  if (!/^application\/json(?:\s*;\s*charset=utf-8)?$/iu.test(req.headers["content-type"] ?? "")) {
    throw new ServiceError(415, "Expected application/json.");
  }
  if (req.headers["content-length"] === undefined) throw new ServiceError(411, "Expected a Content-Length.");
  const length = Number(req.headers["content-length"]);
  if (length > max) throw new ServiceError(413, "Request body is too large.");
  try {
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    return flatStrings(Buffer.concat(chunks));
  } catch {
    throw new ServiceError(400, "Expected valid UTF-8 JSON with unique string fields.");
  }
}

function json(res, status, data) {
  const body = Buffer.from(JSON.stringify(data));
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
    "Content-Length": body.length,
    "Connection": "close",
  });
  res.end(body);
}

async function main() {
  const { values } = parseArgs({ options: { port: { type: "string", default: "0" } } });
  if (!/^\d{1,5}$/u.test(values.port) || Number(values.port) > 65_535) {
    throw new Error("--port must be between 0 and 65535.");
  }
  const token = process.env.ROCX_EDITOR_SERVICES_TOKEN ?? "";
  if (token.length < 32 || token.length > 128 || /[^\x21-\x7e]/u.test(token)) {
    throw new Error("Set ROCX_EDITOR_SERVICES_TOKEN to a private printable token of 32–128 characters.");
  }
  const bearer = Buffer.from(`Bearer ${token}`);
  const rewrite = createRewriteService();
  const proofread = createProofreadService();
  const server = createServer({
    headersTimeout: 5_000, requestTimeout: 5_000, connectionsCheckingInterval: 1_000,
  }, async (req, res) => {
    const controller = new AbortController();
    res.once("close", () => controller.abort());
    try {
      if (req.headers.origin !== undefined || !matchesBearer(req.headers.authorization, bearer)) {
        throw new ServiceError(403, "Forbidden.");
      }
      if (req.method === "GET" && req.url === "/api/rewrite/status") {
        json(res, 200, { mode: rewrite.mode });
      } else if (req.method === "POST" && req.url === "/api/rewrite") {
        const payload = await readPayload(req, REWRITE_MAX_BODY);
        const replacement = await rewrite.rewrite(payload, controller.signal);
        json(res, 200, { mode: rewrite.mode, replacement });
      } else if (req.method === "POST" && req.url === "/api/language/check") {
        const payload = await readPayload(req, PROOFREAD_MAX_BODY);
        if (Object.keys(payload).length !== 2 || !Object.hasOwn(payload, "text") || !Object.hasOwn(payload, "language")) {
          throw new ServiceError(400, "Expected text and language.");
        }
        json(res, 200, await proofread.check(payload.text, payload.language, controller.signal));
      } else {
        throw new ServiceError(404, "Not found.");
      }
    } catch (error) {
      if (!res.destroyed) {
        if (error instanceof ServiceError) json(res, error.status, { error: error.message });
        else json(res, 500, { error: "Editor services unavailable." });
      }
    }
  });
  server.on("error", () => {
    console.error("Cannot bind the editor services loopback server.");
    process.exitCode = 1;
  });
  server.listen(Number(values.port), "127.0.0.1", () => {
    const port = server.address().port;
    console.log(`Editor services listening at http://127.0.0.1:${port}`);
  });
}

try {
  await main();
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
