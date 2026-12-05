# Run the rocx editor bundle

## Build the archive

From a checkout with `rocx-web` and the native service adapters integrated:

```sh
just _build-editor
python3 tools/bundle_editor.py --build-native target/rocx-editor.tar
```

The builder needs Node, Python, Rust/Cargo and the native toolchain used by
the PostgreSQL client. For Linux that includes a C compiler, `pkg-config`
and OpenSSL development headers. Python is used by the build helper only,
not by the packaged entrypoint or the editor service.

## Run the archive

Extract the archive on a POSIX host matching the native binary's OS and
architecture (and, on Linux, compatible glibc and OpenSSL 3 libraries).
Have the supported Node version (26.13.1) on `PATH`:

```sh
tar -xf rocx-editor.tar
./rocx-editor/start-editor --port 8000
```

Open <http://127.0.0.1:8000/>. The editor binds only to loopback. No Python,
`uv`, Rust, npm install, Java, or checkout is required to run it. The bundle
contains the native editor executable, compiled Svelte assets, and the local
Node proofreading/rewrite adapter. Ctrl-C stops both editor processes.

For proofreading, run LanguageTool independently and set
`ROCX_LANGUAGETOOL_URL` on the editor launcher. The launcher never installs
or starts LanguageTool. With no override, it uses
`http://127.0.0.1:8081`; if the service is unreachable the editor still works.
Rewrite uses the local example provider unless you configure a provider
with `ROCX_AI_BASE_URL`, `ROCX_AI_MODEL` and `ROCX_AI_API_KEY`.

Open, edit and download without a database. To enable durable saves,
set `ROCX_DATABASE_URL` as described in [PostgreSQL setup](POSTGRES-LIBRARY.md).
Keep the same database when restarting or replacing the editor. Keep database
credentials and API keys in the editor host environment, not in frontend
configuration or the archive.

## Container

The runtime image is built from the same native archive: place it at
`target/rocx-editor.tar` in the source checkout, then run
`docker build -f services/editor/Dockerfile -t rocx-editor .`.
Build and run for the architecture of the archive. The Docker image
contains no checkout, Rust compiler, Python or Java runtime.

On Linux, run `docker run --rm --init --network host rocx-editor` to
make the loopback editor available to a browser on that Linux host.
It does not listen on an external interface. Pass the optional database
and language service URLs with `-e` to Docker. Host networking lets
the editor reach the loopback ports exposed by the independent Compose
PostgreSQL and LanguageTool containers; a separate bridge-network
`-p` mapping does not expose a loopback-only process inside its container.

Alternatively, with the native archive at `target/rocx-editor.tar`,
`docker compose up --build -d --wait editor` starts only the editor.
For the optional services, start `postgres` and `languagetool` separately.
Set `ROCX_EDITOR_PORT` to change the editor bind port or
`ROCX_DATABASE_URL` to enable durable saves. Stop the editor with
`docker compose stop editor`; this does not stop either independent service
or remove PostgreSQL's volume.

## Test the installed entrypoint

From the source checkout, after building the runtime image above:

```sh
docker run --rm --network none --entrypoint node \
  --mount "type=bind,src=$PWD/tools/smoke_editor_entrypoint.mjs,dst=/tmp/smoke.mjs,readonly" \
  rocx-editor /tmp/smoke.mjs /opt/rocx-editor/start-editor
```

This runs the unpacked entrypoint from outside the bundle directory. It
checks the compiled UI, the private adapter, bind conflicts, shutdown and
restart. It does not replace the full editor journeys against PostgreSQL and
standalone LanguageTool.
