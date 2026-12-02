# Rocx-authored catalog layout audit

This is an admission checkpoint for [Forgejo #57](http://forgejo.home/reinder/rocx/issues/57),
not a layout fidelity result. It covers the 15 files in the public
[all-features catalog](../examples/ALL_FEATURES.md), including the template
and edited variants. It does not change the layout profile.

- **Package identity:** independently author the artifacts in Rust, an
  installed Python wheel, and the installed npm tarball in Node. Compare
  complete DOCX ZIP bytes, not only XML payloads. The ordinary authoring
  catalog check also inspects the artifacts independently with `python-docx`.
- **Cold admission:** open each binding's own bytes in a new sectioned-layout
  session with the pinned 12 pt DejaVu font. Native Rust
  `open_sized_section_pages`, installed Python `open_sized_section_pages`,
  and experimental Wasm `openSizedSectionPages` must each match the exact
  [first-outcome baseline](../crates/rocx-layout/tests/catalog-admission.json).
  The Wasm probe runs in Node, not a browser.
- **Layout qualification:** `not_run` in this report. Opening successfully
  (even with the same page count) is not evidence of equivalent geometry,
  source hits, selection, warm/cold reflow, or exact export. A rejection is
  not evidence about any later guards. The isolated layout fixtures are
  tested separately and do not count toward full catalog support.

The audit produces one JSON report on stdout after checking all three
artifact inventories and all three admission reports. Missing, extra,
byte-different or unexpectedly admitted/rejected artifacts fail the audit.
Expected rejections are successful **inventory** results; pass
`--require-supported` to make any rejection return an unsuccessful exit
status. That flag is only an admission gate, never a layout qualification
gate. Review baseline changes explicitly when a guard changes.

## Baseline

On `f470652`, all 15 ZIPs matched across Rust, the installed CPython 3.15.2
wheel, and the installed npm package on Node 26.13.1. All three layout
consumers returned the same first diagnostics; none of the 15 packages
opens in the sectioned profile:

| First diagnostic | Packages |
| --- | ---: |
| `section 1: unsupported lineStart` | 7 |
| `styles: unsupported w:spacing in w:pPr` | 5 |
| `body block 1: unsupported w:tblLook attribute w:firstColumn` | 2 |
| `body block 2: inline 1: unsupported inline control property w:lock` | 1 |

Use the JSON baseline for the per-variant messages. Do not infer support
for later content from the point where an artifact first rejects.

The six audit tests and the end-to-end checks for strict rejection and
missing inventory passed. Separately, 60 existing native/Wasm fixture parity
cases and the installed Python fixture consumer with native comparison
passed. They do not qualify any of the 15 catalog artifacts.

## Reproduce

Use the versions in `.python-version` and `.nvmrc`, stable Rust with
`wasm32-unknown-unknown`, `uv`, npm, and the matching `wasm-bindgen` CLI
(see [`install_wasm_bindgen.sh`](../tools/ci/install_wasm_bindgen.sh)). From
the checkout root, run in Bash. This candidate audit uses one cleaned
scratch area; it is not the separate packed release provenance check.

```bash
(
  set -euo pipefail
  root=$PWD
  scratch=$(mktemp -d "${TMPDIR:-/tmp/opencode}/rocx-catalog.XXXXXXXX")
  trap 'rm -rf -- "$scratch"' EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  export CARGO_TARGET_DIR="$scratch/target" CARGO_BUILD_JOBS=2
  export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
  export PYTHONDONTWRITEBYTECODE=1
  test "$(node --version)" = "v$(cat .nvmrc)"
  uv venv --python "$(cat .python-version)" "$scratch/venv"
  python="$scratch/venv/bin/python"
  maturin=(uvx --python "$(cat .python-version)" --from maturin==1.16.0 maturin)
  "${maturin[@]}" build --locked --compatibility off --out "$scratch/wheel" -i "$python"
  (cd crates/rocx-layout && "${maturin[@]}" build --locked --compatibility off \
      --out "$scratch/wheel" -i "$python")
  uv pip install --python "$python" "$scratch/wheel/"*.whl 'python-docx==1.2.0'

  mkdir "$scratch/tree" "$scratch/node" "$scratch/npm"
  # Stage package inputs from this checkout without its ignored build output.
  git ls-files -z LICENSE README.md crates/rocx-core examples/javascript javascript \
    | tar --null -T - -cf - | tar -xf - -C "$scratch/tree"
  (cd "$scratch/tree/javascript" && npm pack --pack-destination "$scratch/npm")
  cp -R examples/javascript/{author.mjs,catalog-node.mjs,catalog.mjs,catalog} "$scratch/node/"
  (
    cd "$scratch/node"
    printf '{"private":true}\n' > package.json
    npm install --engine-strict --ignore-scripts --offline --no-audit --no-fund \
      --no-save "$scratch/npm/"*.tgz
    node catalog-node.mjs "$root/crates/rocx-core/tests/fixtures/images" "$scratch/js"
  )
  "$python" tools/check_examples.py --output-dir "$scratch/native" --javascript-dir "$scratch/js"

  cargo build --locked -p rocx-layout --example catalog_admission
  cargo build --locked --release --manifest-path javascript/experimental-layout/Cargo.toml \
    --target wasm32-unknown-unknown
  wasm-bindgen --target web --out-dir "$scratch/layout" --out-name rocx \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/rocx_js_experimental_layout.wasm"
  printf '{"type":"module"}\n' > "$scratch/layout/package.json"
  "$python" tools/test_catalog_layout.py
  "$python" tools/check_catalog_layout.py "$scratch/native" "$scratch/js" \
    "$CARGO_TARGET_DIR/debug/examples/catalog_admission" "$scratch/layout/rocx.js"
)
```

The remaining #57 gates are to admit the catalog's supported combinations,
check source-read-only versus editable content, compare geometry and
hits/selection, verify warm/cold reflow and exact cross-host exports with
independent readback, exercise layout in browser Wasm, render representative
pages, and measure cold open, edit latency and cache memory. The
[real-document corpus](LAYOUT-PLAN.md) is a separate gate.
