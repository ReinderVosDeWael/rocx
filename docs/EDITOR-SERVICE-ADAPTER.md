# Optional editor text services

The native editor owns documents, revisions and same-origin browser API
requests. The optional HTTP bridge sees only explicitly submitted text,
language or rewrite instruction. It has no document, session, file or
database routes. The browser never contacts it directly. The editor can run
without the bridge, Node, or Java; in that configuration the bridge's
proofreading and rewrite functions are not available.

## Independent services

The [standalone LanguageTool container](../services/languagetool/README.md)
already runs the upstream Java service without Python or Node. Keep it on a
private network, and configure its origin with `ROCX_LANGUAGETOOL_URL` on the
bridge. The editor does not provision Java or contain the release ZIP. The
bridge accepts an HTTP or HTTPS origin from the operator, not from a
browser request, and never falls back to a different service.

For checkout development on POSIX with Node 26, Java 17+, and `unzip`:

```sh
node tools/languagetool-runtime.mjs prepare
node tools/languagetool-runtime.mjs serve --port 8081
```

`prepare` checks the pinned upstream LanguageTool 6.6 ZIP size and SHA-256
before extraction. The private cache defaults to
`$XDG_CACHE_HOME/rocx/languagetool` or `~/.cache/rocx/languagetool`; set
`ROCX_LANGUAGETOOL_CACHE` or use `--cache-dir` to override it. Specify
`ROCX_LANGUAGETOOL_ARCHIVE` or `--archive /path/to/LanguageTool-6.6.zip`
for a local archive, and `--offline` to forbid downloading. An installed
cache can start offline without `unzip` or the archive. `serve` replaces the
launcher with the loopback Java process; send `SIGTERM` to stop it. A
download gets at most ten minutes total and retries once on a 30-second
idle timeout, without resuming partial input.

Run the optional bridge on the same host as the native editor. It needs
Node, but neither Python nor Java. Give both processes the same private
`ROCX_EDITOR_SERVICES_TOKEN` (32–128 printable ASCII characters, no spaces),
and configure the editor with `ROCX_EDITOR_SERVICES_URL=http://127.0.0.1:8082`.
Do not expose the bridge through a reverse proxy or ship its token to the
client.

```sh
node tools/serve-editor-services.mjs --port 8082
```

With no provider configuration, rewrite uses deterministic local example
wording. To enable a provider, set `ROCX_AI_BASE_URL` and `ROCX_AI_MODEL`
on the bridge; `ROCX_AI_API_KEY` is optional. The bridge accepts HTTPS API
bases and HTTP literal loopback IPs only. It sends just the selected text
and instruction, in the request body, to `/chat/completions`. Proofreading
sends only the submitted text and language as form fields with
`inputLogging=no`. Neither adapter follows redirects or uses ambient proxy
settings. Reply size, duration and concurrency are capped, and errors
contain no upstream response details.

## Native host integration

After same-origin and request validation, the native host can call the
fixed `EditorServices` actions defined in
[`editor_services.rs`](../crates/rocx-web/src/editor_services.rs). The
bridge accepts `GET /api/rewrite/status`,
`POST /api/rewrite` (`{"text":"…","instruction":"…"}`), and
`POST /api/language/check` (`{"text":"…","language":"en-US"}`), and
returns the existing editor JSON envelopes. POSTs require
`Content-Type: application/json` and `Content-Length`. The host sends only
the route's JSON fields, not browser headers, cookies, document bytes,
or operator credentials for upstream services.

For a local stack using a built host, let the launcher mint the private
bridge token and manage the service process groups:

```sh
node tools/run-editor-stack.mjs --port 8000 --editor-services -- path/to/rocx-web
```

The launcher appends `--port` to the supplied host command. It does not
probe or start LanguageTool if `ROCX_LANGUAGETOOL_URL` is set, and does
not spawn a bridge if `ROCX_EDITOR_SERVICES_URL` is set. Shut down with
`SIGINT` or `SIGTERM`.

## Qualification

```sh
node --test tools/tests/test-editor-services.mjs tools/tests/test-editor-service-launchers.mjs
```

A separate run installed the real pinned upstream ZIP in a fresh cache,
reopened it offline, waited for `/v2/languages`, and got both a grammar
and a spelling correction after an astral character through the Node
adapter. Provider checks use local HTTP stand-ins, not a live model.
