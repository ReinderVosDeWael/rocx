#!/usr/bin/env bash
# Forgejo #1: ordinary Rust builds must not share an unhashed rocx rlib.
set -euo pipefail
cd "$(dirname "$0")/../.."

temp_base=${TMPDIR:-/tmp/opencode}
[[ -d "$temp_base" ]] || temp_base=/tmp
scratch=$(mktemp -d "$temp_base/rocx-shared-target.XXXXXXXX")
trap 'rm -r -- "$scratch"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
target="$scratch/target"
export CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0
unset CARGO_BUILD_BUILD_DIR

stable=${ROCX_STABLE_TOOLCHAIN:-stable}
msrv=${ROCX_MSRV_TOOLCHAIN:-1.88}
if [[ "$(rustc "+$stable" --version)" == "$(rustc "+$msrv" --version)" ]]; then
    echo "Use two different Rust compilers for the shared-target witness." >&2
    exit 1
fi

manifest=javascript/experimental-layout/Cargo.toml
font=crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf

# Warm the root library with its example features, then use it from a
# different (not yet built) example after the nested workspace runs.
cargo "+$stable" run --locked --quiet --target-dir "$target" \
    -p rocx --example plain -- "$scratch/stable.docx"
cargo "+$msrv" run --locked --quiet --target-dir "$target" \
    --manifest-path "$manifest" --example fixture -- "$font" > "$scratch/msrv.json"
cargo "+$stable" run --locked --quiet --target-dir "$target" \
    -p rocx --example notes -- "$scratch/notes.docx"
cargo "+$stable" run --locked --quiet --target-dir "$target" \
    --manifest-path "$manifest" --example fixture -- "$font" > "$scratch/stable.json"
cargo "+$msrv" run --locked --quiet --target-dir "$target" \
    -p rocx --example plain -- "$scratch/msrv.docx"

# The top-level librocx.rlib export may still be unhashed. It is not the
# dependency artifact passed to rustc via --extern.
if [[ -n "$(find "$target" -type f -path '*/deps/librocx.rlib' -print -quit)" ]]; then
    echo "Found a shared, unhashed rocx dependency artifact." >&2
    exit 1
fi
if [[ -z "$(find "$target" -type f -path '*/deps/librocx-*.rlib' -print -quit)" ]]; then
    echo "No hashed rocx dependency artifact found in the run-owned target." >&2
    exit 1
fi
cmp "$scratch/msrv.json" "$scratch/stable.json"
cmp "$scratch/msrv.docx" "$scratch/stable.docx"
echo "Shared-target native fixture and DOCX agree across $msrv and $stable."
