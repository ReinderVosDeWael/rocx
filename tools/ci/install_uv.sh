#!/usr/bin/env bash
# Use the pinned release asset, not GitHub API version discovery.
set -euo pipefail
test "$(uname -sm)" = "Linux x86_64"
version=0.13.10
archive=uv-x86_64-unknown-linux-gnu
digest=bf65ac1a0af10f92c522d91ac096c7c0a39657647b155577e7836c2cbbb4526c
scratch=$(mktemp -d "${RUNNER_TEMP:?}/uv.XXXXXXXX")
cd "$scratch"
curl --fail --silent --show-error --location --retry 3 --retry-all-errors \
    --max-time 60 "https://github.com/astral-sh/uv/releases/download/$version/$archive.tar.gz" \
    --output "$archive.tar.gz"
printf '%s  %s\n' "$digest" "$archive.tar.gz" | sha256sum --check --status
tar -xzf "$archive.tar.gz" --strip-components=1 "$archive/uv" "$archive/uvx"
rm -- "$archive.tar.gz"
test "$(./uv --version | awk '{print $2}')" = "$version"
printf '%s\n' "$scratch" >> "${GITHUB_PATH:?}"
