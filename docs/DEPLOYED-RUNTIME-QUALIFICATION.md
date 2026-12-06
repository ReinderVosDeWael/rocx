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
Cargo's transient cache is mounted and audited separately from the runtime
filesystem. A regular, non-executable PyO3 sparse-index record is optional
workspace resolution metadata, not an installed dependency. The image,
bundle, native linkage and process checks have no registry exception.

## Guarded formatting cutover (#277)

For the [#275 cutover](http://forgejo.home/reinder/rocx/pulls/275), generate
the independent python-docx fixture from the core parity inputs in an
interop test environment:

```sh
scratch=$(mktemp -d)
trap 'rm -r -- "$scratch"' EXIT
python - "$scratch/guarded-format-source.docx" <<'PY'
from pathlib import Path
import runpy
import sys

generate = runpy.run_path("javascript/tests/parity/editor.py")["generate_guarded_format"]
generate(Path(sys.argv[1]))
PY
```

Add `--guarded-format-fixture "$scratch/guarded-format-source.docx"` to
all three runs above: unpacked archive, declared editor image entrypoint,
and the committed `just demo 0`. This requires whole-run Bold over a
legacy thick underline to retain the underline and all unrelated content.
Undo must download the exact input. A partial split on the same run and
Bold on `mirrorIndents` must each return 422 with the same history, head,
and bytes. The older `113bbaee` candidate fails this witness; its ordinary
Bold smoke is not evidence for #277.

## Scope

Record the editor archive and executable SHA-256s, final image ID, qualified
commit, and whether durable and proofreading checks ran. This is a deployment smoke,
not a replacement for the browser, installed SDK, or independent OOXML
gates. It makes no claim about Python availability in build images, in
the test runner, or in the separately shipped Python SDK.

## Cutover candidate replay

Independently replayed `113bbaee06c978b8ad70cd10aed0364409cc4979` from a
clean `git archive` on Linux x86-64. Used Node 26.13.1 and the unmodified
`just bundle-editor` and `docker build -f services/editor/Dockerfile`
recipes. The test passed the resulting archive and image to the commands
above, using `--exercise-library` against a run-owned Compose PostgreSQL
19.0 and `--languagetool-image` against the real LanguageTool 6.6 image.
Separately replayed the checked-in `just demo 0` with `--demo-checkout`
and an audited clean dev image. No host Python, uv, or SDK was mounted
into the tested runtime. The test removed its scratch archives, containers,
private PostgreSQL volume and local image tag afterward.

| Tested item | SHA-256 |
| --- | --- |
| Editor archive | `791e9e44b35ae68569c3a7371fa0efdb13386fb2f646e061ff7b84dab68f5832` |
| Editor executable in both archive and image | `f9986454d46048f2c47d3b427e0cfb711a7025df15ca4f1c9b92c1932122fa47` |
| Editor runtime image | `deb0726840ee5116c9d67502ef9c9847c236d03d09998d2b19590842729daf0e` |
| Node archive-smoke base image | `abe7e5a82b61a8ef67b315b85497c9e65173387ccf2f4a029248184b8e020be5` |
| PostgreSQL 19 image | `cac45fb483caee3668946088a1c0532db89d5285c28dbfeac889b4068296e06f` |
| LanguageTool 6.6 image | `b3a29daeb523fbf04a114d0b0e1ec87d24d678bf41e4685453589baa57a53792` |
| `just demo` dev image | `9d35706fec0191314a939715f95cb59ed1f5f7ca3cf03ebc5ad407ab1eea6499` |
| Native host built by `just demo` in that image | `f438d8807372795b458630f923ba9964c5caa680550f37b8e28d513b43220c0a` |

The archive and image passed direct write, stale-write rejection, reopen,
exact undo/export and selection-limited Bold with independent OOXML
readback. The real PostgreSQL service preserved original and edited bytes
through editor restarts, rejected stale restore, and replayed the exact
restore receipt after another restart. The real proofreading service
corrected `definately` at UTF-16 offset 5, following an astral character.
The native executable linked only the system loader, libc, libgcc and
OpenSSL libraries.

This supports the **bounded** toolbar profile in the deployed host. The
[34 native toolbar witnesses](NATIVE-EDITOR-HTTP-PARITY.md) separately
cover the broader HTTP surface and guarded source-format parity. Moving the
strict profile, inherited toggle resolution and run reconstruction into
`rocx-core` remains a follow-up; neither replay admits unmodeled Word
formatting or replaces that work.
