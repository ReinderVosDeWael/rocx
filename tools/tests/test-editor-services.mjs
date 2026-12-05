import assert from "node:assert/strict";
import { createServer } from "node:http";
import { once } from "node:events";
import { test } from "node:test";
import { createProofreadService, createRewriteService, ServiceError } from "../editor-services.mjs";

async function listening(t, handler) {
  const server = createServer(handler);
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => new Promise((resolve) => {
    server.close(resolve);
    server.closeAllConnections();
  }));
  return `http://127.0.0.1:${server.address().port}`;
}

async function read(req) {
  let text = "";
  req.setEncoding("utf8");
  for await (const chunk of req) text += chunk;
  return text;
}

const rewritePayload = { text: "in order to 🌱", instruction: "Make concise." };
const completion = (content) => JSON.stringify({ choices: [{ finish_reason: "stop", message: { content } }] });
const provider = (origin, options) => createRewriteService({
  ROCX_AI_BASE_URL: `${origin}/prefix/v1/`, ROCX_AI_MODEL: "model", ROCX_AI_API_KEY: "hidden",
}, options);
const proofreader = (origin, options) => createProofreadService({ ROCX_LANGUAGETOOL_URL: origin }, options);
const isStatus = (status) => (error) => error instanceof ServiceError && error.status === status;

test("example rewrite is offline and validates exact, bounded plain-text input", async () => {
  const service = createRewriteService({});
  assert.equal(service.mode, "example");
  assert.equal(await service.rewrite(rewritePayload), "to 🌱");
  assert.equal(await service.rewrite({ ...rewritePayload, text: "áin order to in order toX" }), "áin order to in order toX");
  for (const text of ["", "first\nsecond", "a\u2028b", "bad\ud800", "a\0b", "🌱".repeat(8_001)]) {
    await assert.rejects(service.rewrite({ ...rewritePayload, text }), isStatus(400));
  }
  await assert.rejects(service.rewrite({ ...rewritePayload, document: "not sent" }), isStatus(400));
  assert.equal(await service.rewrite({ ...rewritePayload, text: "🌱".repeat(8_000) }), "🌱".repeat(8_000));
});

test("rewrite provider contacts only the configured API and sends only selection and instruction", async (t) => {
  const calls = [];
  const origin = await listening(t, async (req, res) => {
    calls.push([req.method, req.url, req.headers.authorization, JSON.parse(await read(req))]);
    res.end(completion("A suggestion 🌱"));
  });
  const service = provider(origin);
  assert.equal(service.mode, "provider");
  assert.equal(await service.rewrite(rewritePayload), "A suggestion 🌱");
  assert.equal(calls.length, 1);
  const [[method, url, token, body]] = calls;
  assert.deepEqual([method, url, token], ["POST", "/prefix/v1/chat/completions", "Bearer hidden"]);
  assert.equal(body.stream, false);
  assert.equal(body.max_tokens, 2_048);
  assert.equal(body.model, "model");
  assert.equal(body.messages.length, 2);
  assert.deepEqual(body.messages[1], { role: "user", content: JSON.stringify(rewritePayload) });
});

test("unsafe endpoints and ambient credentials are not accepted or exposed", async () => {
  for (const url of [
    "http://example.org/v1", "http://localhost/v1", "http://2130706433/v1", "http://127.1/v1",
    "https://user:secret@example.org/v1", "https://example.org/v1?q=secret", "https://example.org:0",
    "https://example.org/v1#secret", "https://example.org\\v1", "https://example.org\n",
  ]) {
    assert.throws(() => createRewriteService({ ROCX_AI_BASE_URL: url, ROCX_AI_MODEL: "model" }),
      (error) => isStatus(400)(error) && !error.message.includes("secret"));
  }
  assert.throws(() => createRewriteService({ ROCX_AI_API_KEY: "secret" }), isStatus(400));
  assert.throws(() => createRewriteService({
    ROCX_AI_BASE_URL: "http://127.0.0.1", ROCX_AI_MODEL: "model", ROCX_AI_API_KEY: "secret\n",
  }), isStatus(400));
  assert.equal(createRewriteService({ ROCX_AI_BASE_URL: "http://[::1]", ROCX_AI_MODEL: "model" }).mode, "provider");
  await assert.rejects(proofreader("http://user:secret@127.0.0.1").check("a", "en-US"),
    (error) => isStatus(503)(error) && !error.message.includes("secret"));
});

test("redirects, upstream errors, non-UTF-8 and malformed or oversized replies are never returned", async (t) => {
  let redirected = 0;
  const other = await listening(t, (_req, res) => { redirected += 1; res.end(); });
  let reply;
  const origin = await listening(t, (_req, res) => reply(res));
  for (const respond of [
    (res) => { res.writeHead(307, { Location: `${other}/surprise` }); res.end(); },
    (res) => { res.writeHead(500); res.end("PRIVATE UPSTREAM MESSAGE"); },
    (res) => res.end(Buffer.from([0xc3, 0x28])),
    (res) => res.end(completion("first\nsecond")),
    (res) => res.end(completion("bad\ud800")),
    (res) => res.end(JSON.stringify({ choices: [{ finish_reason: "length", message: { content: "incomplete" } }] })),
    (res) => { res.write("x".repeat(128 * 1024)); res.end("over"); },
  ]) {
    reply = respond;
    await assert.rejects(provider(origin).rewrite(rewritePayload), {
      status: 502, message: "The rewrite provider could not return a suggestion.",
    });
  }
  reply = (res) => { res.writeHead(307, { Location: `${other}/surprise` }); res.end(); };
  await assert.rejects(proofreader(origin).check("secret", "en-US"), isStatus(503));
  assert.equal(redirected, 0);
});

test("rewrite limits concurrency, stops a trickling reply, and frees cancelled slots", async (t) => {
  let number = 0;
  let entered;
  const arrivals = new Promise((resolve) => { entered = resolve; });
  const origin = await listening(t, async (req, res) => {
    await read(req);
    number += 1;
    if (number > 4) { res.end(completion("Recovered")); return; }
    res.write(" ");
    const trickle = setInterval(() => res.write(" "), 15);
    res.once("close", () => clearInterval(trickle));
    if (number === 4) entered();
  });
  const service = provider(origin, { timeoutMs: 700 });
  const abort = new AbortController();
  const pending = [
    assert.rejects(service.rewrite(rewritePayload, abort.signal), isStatus(502)),
    ...Array.from({ length: 3 }, () => assert.rejects(service.rewrite(rewritePayload), isStatus(504))),
  ];
  await arrivals;
  await assert.rejects(service.rewrite(rewritePayload), isStatus(502));
  abort.abort();
  await pending[0];
  assert.equal(await service.rewrite(rewritePayload), "Recovered");
  await Promise.all(pending);
});

test("proofreading sends body only and accepts UTF-16 scalar-boundary matches", async (t) => {
  const text = "🌱 teh";
  const received = [];
  const origin = await listening(t, async (req, res) => {
    received.push([req.method, req.url, req.headers.authorization, Object.fromEntries(new URLSearchParams(await read(req)))]);
    res.end(JSON.stringify({
      language: { code: "en-US" }, matches: [{
        offset: 3, length: 3, message: "Spelling", replacements: [{ value: "the" }],
        context: { text: "Do not relay provider context" },
      }],
    }));
  });
  const service = proofreader(origin);
  assert.deepEqual(await service.check(text, "en-US"), {
    matches: [{ offset: 3, length: 3, message: "Spelling", replacements: ["the"] }], language: "en-US",
  });
  assert.deepEqual(received, [["POST", "/v2/check", undefined, { text, language: "en-US", inputLogging: "no" }]]);
  await assert.rejects(service.check("🌱".repeat(10_001), "en-US"), isStatus(413));
  await assert.rejects(service.check("paragraph", "auto"), isStatus(400));
  await assert.rejects(service.check("broken\udfff", "en-US"), isStatus(400));
  assert.equal(received.length, 1);
});

test("proofreading rejects bad ranges and languages; one timeout releases the busy slot", async (t) => {
  let response;
  let pendingSocket;
  const origin = await listening(t, (_req, res) => {
    if (response) res.end(JSON.stringify(response));
    else pendingSocket?.();
  });
  const service = proofreader(origin, { timeoutMs: 150 });
  const valid = { language: { code: "en-US" }, matches: [] };
  for (const variant of [
    { ...valid, language: { code: "en-GB" } },
    { ...valid, matches: [{ offset: 1, length: 1, message: "bad", replacements: [] }] },
    { ...valid, matches: [{ offset: 2, length: 1, message: "bad\ud800", replacements: [] }] },
  ]) {
    response = variant;
    await assert.rejects(service.check("🌱x", "en-US"), isStatus(503));
  }
  response = null;
  const arrival = new Promise((resolve) => { pendingSocket = resolve; });
  const pending = assert.rejects(service.check("🌱x", "en-US"), isStatus(503));
  await arrival;
  await assert.rejects(service.check("🌱x", "en-US"), /busy/);
  await pending;
  response = valid;
  assert.deepEqual(await service.check("🌱x", "en-US"), { language: "en-US", matches: [] });
});
