# Standalone LanguageTool service

Runs the official LanguageTool 6.6 Java `org.languagetool.server.HTTPServer` as
one foreground process, independently of Node, Python, and the rocx editor.
The service does not configure remote rules, databases, or CORS. Keep it on a
private network: it has no authentication and must not be exposed publicly.

## Container

```sh
docker build -t rocx-languagetool:6.6 ./services/languagetool
docker network create --internal rocx-language-private
docker run --rm --network rocx-language-private --name languagetool rocx-languagetool:6.6
```

Peers on that network use `http://languagetool:8081`; the example publishes no
host ports. If a host client needs access, publish only to loopback
(`127.0.0.1:8081:8081`). The image listens on the container interface, has a
`/v2/languages` healthcheck, runs as UID/GID `10001`, and requires no environment
variables. Java 21 is included. Allow memory headroom above the 768 MiB JVM heap.
Stop the container with `SIGTERM` or `docker stop`; no separate worker process
or shutdown endpoint is needed.

The build verifies the
[upstream ZIP](https://languagetool.org/download/LanguageTool-6.6.zip) against
[the published SHA-256](https://forum.languagetool.org/t/ann-languagetool-6-6/11206):
`53600506b399bb5ffe1e4c8dec794fd378212f14aaf38ccef9b6f89314d11631`.
The runtime image preserves `COPYING.txt` (LGPL 2.1), `third-party-licenses/`,
and the rest of the distribution under `/opt/languagetool`. Upstream source is
[tag `v6.6`](https://github.com/languagetool-org/languagetool/tree/v6.6).

## Host development

From the checkout root, with the Node version pinned in `.nvmrc` and Java
17+ on `PATH` (`unzip` is needed for the first install):

```sh
just language-service 8081
```

The Node launcher verifies the pinned ZIP before installing it to a user cache, then
replaces itself with Java bound to `127.0.0.1` only. `SIGTERM` stops that JVM.
`prepare` installs without starting a server. Set `ROCX_LANGUAGETOOL_CACHE` or
pass `--cache-dir` to override the default (`$XDG_CACHE_HOME/rocx/languagetool`
or `~/.cache/rocx/languagetool`). Set `ROCX_LANGUAGETOOL_ARCHIVE` or use
`--archive ZIP` for an existing copy; add `--offline` to prohibit downloading.
A complete cache works offline without the archive.

## Native HTTP contract

- Readiness: `GET /v2/languages` returns HTTP 200 and a JSON array with
  `longCode` values such as `en-US`, `en-GB`, and `de-DE`. This confirms the
  server is ready to accept requests, not that every language model is warm.
- Check: `POST /v2/check`, `Content-Type: application/x-www-form-urlencoded`.
  Send fields `text`, `language`, and `inputLogging=no` in the UTF-8 form body;
  never put document text in the URL. A 200 response includes
  `language.code` and `matches`, each with `offset`, `length`, `message`, and
  `replacements` (objects with a `value` field). Offsets and lengths count
  Java/JavaScript UTF-16 code units.
- Configured limits: 20,000 UTF-16 units, 20-second check budget, fixed worker
  pools and overload thresholds. Clients should use a deadline and treat
  connection failures or a non-200 response as unavailable; never send the
  text elsewhere as a fallback.
  Keep this endpoint in operator configuration, not in document or request data.

With a verified ZIP, prepare offline and check the real service:

```sh
node tools/languagetool-runtime.mjs prepare --offline --archive /path/to/LanguageTool-6.6.zip
just language-service 8081
```

In a separate terminal:

```sh
curl --fail http://127.0.0.1:8081/v2/languages
```
