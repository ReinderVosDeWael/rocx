#!/usr/bin/env bash
# Use the pinned release asset, not GitHub API version discovery.
set -euo pipefail
test "$(uname -sm)" = "Linux x86_64"
version=0.13.10
archive=uv-x86_64-unknown-linux-gnu
digest=bf65ac1a0af10f92c522d91ac096c7c0a39657647b155577e7836c2cbbb4526c
scratch=$(mktemp -d "${RUNNER_TEMP:?}/uv.XXXXXXXX")
cd "$scratch"

download() {
    curl --fail --silent --show-error --location --retry 2 --retry-all-errors \
        --max-time 60 "$1" --output "$2"
}

if download "https://github.com/astral-sh/uv/releases/download/$version/$archive.tar.gz" "$archive.tar.gz"; then
    printf '%s  %s\n' "$digest" "$archive.tar.gz" | sha256sum --check --status
    tar -xzf "$archive.tar.gz" --strip-components=1 "$archive/uv" "$archive/uvx"
    rm -- "$archive.tar.gz"
else
    echo "uv release download unavailable; trying the pinned PyPI wheel."
    wheel="uv-$version-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
    wheel_path=8b/99/fad906311e48fce22e4db71ee4c3df29bdb17b29eb36878f52b8dcd79237
    wheel_digest=7cc9c41b43d583e34c781fd3446405b06e9c5fa2db468ce2a534d353db6429e5
    download "https://files.pythonhosted.org/packages/$wheel_path/$wheel" "$wheel"
    printf '%s  %s\n' "$wheel_digest" "$wheel" | sha256sum --check --status
    for binary in uv uvx; do
        unzip -p "$wheel" "uv-$version.data/scripts/$binary" > "$binary"
        chmod +x "$binary"
    done
    rm -f -- "$archive.tar.gz" "$wheel"
fi

test "$(./uv --version | awk '{print $2}')" = "$version"
test "$(./uvx --version | awk '{print $2}')" = "$version"
printf '%s\n' "$scratch" >> "${GITHUB_PATH:?}"
