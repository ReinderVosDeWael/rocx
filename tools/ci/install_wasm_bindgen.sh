#!/usr/bin/env bash
# Install the pinned upstream CLI on Forgejo's Linux x86-64 runner.
set -euo pipefail
test "$(uname -sm)" = "Linux x86_64"
version=0.2.130
archive="wasm-bindgen-$version-x86_64-unknown-linux-musl"
digest=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f
scratch=$(mktemp -d "${RUNNER_TEMP:?}/wasm-bindgen.XXXXXXXX")
cd "$scratch"
curl --fail --silent --show-error --location --retry 3 \
    "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$version/$archive.tar.gz" \
    --output "$archive.tar.gz"
printf '%s  %s\n' "$digest" "$archive.tar.gz" | sha256sum --check --status
tar -xzf "$archive.tar.gz" --strip-components=1 "$archive/wasm-bindgen"
test "$(./wasm-bindgen --version)" = "wasm-bindgen $version"
printf '%s\n' "$scratch" >> "${GITHUB_PATH:?}"
