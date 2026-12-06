# Qualify the native deployment (#266)

Run these checks on Linux with Docker Engine and `readelf` (binutils). The
Python **test driver** runs on the test host, not inside the tested containers.
It inspects the final image filesystem and the native editor executable for
Python runtime files, library dependencies and Python/PyO3 symbols, then
starts the actual shipped entrypoint in the same audited container. An empty
`PATH`, a build dependency list, or starting the service with the test
driver's Python is not equivalent evidence.

## Runtime images and editor archive

Build the native bundle and editor image using the
[deployment instructions](NATIVE-EDITOR-BUNDLE.md). The following commands
assume the `rocx-editor` tag refers to that image, `rocx-languagetool` refers
to the separately built LanguageTool image, and the fixture is the
independently generated preserving fixture committed alongside the HTTP tests.

```sh
fixture=crates/rocx-web/tests/fixtures/preserving.docx
python3 tools/check_deployed_runtime.py \
  --audit-image postgres:19-alpine \
  --editor-bundle target/rocx-editor.tar \
  --editor-base-image node:26.13.1-trixie-slim \
  --fixture "$fixture"
python3 tools/check_deployed_runtime.py \
  --editor-image rocx-editor --languagetool-image rocx-languagetool \
  --fixture "$fixture"
```

The first command starts `start-editor` from the unpacked archive in a
clean image and checks that editing still works with proofreading offline.
The second uses the editor image's declared entrypoint and starts the actual
LanguageTool image. Both exercise preserving upload, direct write, rejection
of a stale write, exact original download, reopening edited bytes, and undo.
They also compare the exact formatted range in a partial Bold export and
require exact undo. Both require the compiled UI from the shipped service.
With LanguageTool available the editor must return a real correction at the
UTF-16 offset following an astral character. The test uses dynamic loopback
ports; don't run it against a production server.

To qualify durable storage, start PostgreSQL from the deployment Compose
configuration in a **separate disposable project** with its own volume and
loopback port. Set `ROCX_DATABASE_URL` to its test application role. Add
`--exercise-library` to the editor image smoke. The driver saves two
revisions, reopens the edited and original exact bytes after restarting the
editor, restores the first revision as a new head, and reads the restored
bytes and full history after another restart. The stale restore must fail and
an exact retry after restart must replay its receipt. The driver writes a
document to this database; never use a shared or production database. Remove
only the run-owned Compose project and its volume afterward.

## `just demo`

Pass a dev image containing compatible Rust, Node and Just binaries (and
normal native build tools), but no Python interpreter, uv, or libpython:

```sh
python3 tools/check_deployed_runtime.py \
  --demo-checkout . --demo-image rocx-demo-dev \
  --fixture crates/rocx-web/tests/fixtures/preserving.docx
```

The driver starts the actual `just demo 0` recipe from a disposable copy
of committed `HEAD`. It does not mount the caller's venv, dependency tree
or home directory. This checks the launcher and native process, not just
an equivalent direct call to `rocx-web`. The full development build needs
normal package/registry access unless the dev image was pre-provisioned.

## Scope

Record the editor archive and executable SHA-256s, final image ID, qualified
commit, and whether durable and proofreading checks ran. This is a deployment smoke,
not a replacement for the browser, installed SDK, or independent OOXML
gates. It makes no claim about Python availability in build images, in
the test runner, or in the separately shipped Python SDK.
