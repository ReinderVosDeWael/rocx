# Run the editor with an independent language service

The Svelte browser client sends an explicit check to the editor's
`POST /api/language/check`. The native editor and its local Node adapter forward the bounded request
to the configured LanguageTool service's `POST /v2/check`. Java, dictionaries
and the LanguageTool engine live only in that service. The browser does not
contact it directly. If it is unavailable, document editing still works.

## Run separately

Start the service on its own host or, for local development, run:

```sh
docker compose up --build -d languagetool
curl --fail http://127.0.0.1:8081/v2/languages
```

Then start the editor, pointing it at that service:

```sh
ROCX_LANGUAGETOOL_URL=http://127.0.0.1:8081 just demo
```

For a non-container setup, `just language-service 8081` starts the same
Java engine on loopback. Its local launcher needs Node and Java 17+, not
Python. The separate container does not need a host installation of either.
The Compose example publishes only to loopback; use a private service
network for a split-host installation. There is no fallback to a public
grammar API.

## Package the editor

`just bundle-editor` creates `target/rocx-editor.tar` with the compiled UI,
native host and local Node adapter. It does **not** include LanguageTool.
Install the supported Node runtime on the editor host; no Python, Java,
Rust compiler or npm installation is needed to launch. See the [native
bundle and optional image instructions](NATIVE-EDITOR-BUNDLE.md).

```sh
tar -xf rocx-editor.tar
cd rocx-editor
ROCX_LANGUAGETOOL_URL=http://127.0.0.1:8081 ./start-editor
```

`just demo` starts only the editor. For a single-command developer setup,
`just dev-stack` supervises the two independent processes on one machine.
The editor server itself does not provision or spawn LanguageTool.

For persistent native DOCX saves, set `ROCX_DATABASE_URL` on the **editor** host, as described in
[PostgreSQL setup](POSTGRES-LIBRARY.md). Use the same database after
restarting or replacing the editor process. Original uploads and saved
revisions are stored there. LanguageTool does not need a database connection.
