#!/usr/bin/env bash
# Point test executables at the exact shared library shipped by managed CPython.
set -euo pipefail
libdir=$("${PYO3_PYTHON:?}" -c 'import sysconfig; print(sysconfig.get_config_var("LIBDIR"))')
soname=$("$PYO3_PYTHON" -c 'import sysconfig; print(sysconfig.get_config_var("INSTSONAME"))')
test -f "$libdir/$soname"
printf 'LD_LIBRARY_PATH=%s%s\n' "$libdir" "${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" >> "${GITHUB_ENV:?}"
