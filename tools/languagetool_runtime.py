"""Provision and run a standalone LanguageTool service with Java 17+ on PATH.

    python3 tools/languagetool_runtime.py prepare [--offline] [--archive ZIP]
    python3 tools/languagetool_runtime.py serve --port 8081 [--offline] [--archive ZIP]

On a cache miss, prepare tries --archive / ROCX_LANGUAGETOOL_ARCHIVE, then the
upstream URL unless --offline was requested. Use
ROCX_LANGUAGETOOL_CACHE or --cache-dir to override the user-private cache.
``serve`` replaces the launcher with the upstream HTTPServer on IPv4 loopback.
"""

import argparse
import hashlib
import os
import shutil
import stat
import sys
import tempfile
import time
from http.client import HTTPException
from pathlib import Path, PurePosixPath
from urllib.error import URLError
from urllib.request import Request, urlopen
from zipfile import BadZipFile, ZipFile


VERSION = "6.6"
DIST_NAME = f"LanguageTool-{VERSION}"
DOWNLOAD_URL = f"https://languagetool.org/download/{DIST_NAME}.zip"
# Upstream release checksum: https://forum.languagetool.org/t/ann-languagetool-6-6/11206
# Independently matched against the official versioned URL and upstream stable alias.
ARCHIVE_SHA256 = "53600506b399bb5ffe1e4c8dec794fd378212f14aaf38ccef9b6f89314d11631"
ARCHIVE_SIZE = 251_998_221
DOWNLOAD_TIMEOUT = 600
CHUNK_SIZE = 1024 * 1024
SERVICE = Path(__file__).resolve().parents[1] / "services" / "languagetool"

_MARKER = ".rocx-archive-sha256"
_JAR = "languagetool-server.jar"


class LanguageToolError(RuntimeError):
    """Provisioning or local runtime failure; never includes document text."""


def _cache_root(cache_dir):
    if cache_dir is None:
        cache_dir = os.environ.get("ROCX_LANGUAGETOOL_CACHE")
    if not cache_dir:
        base = os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache"
        cache_dir = Path(base) / "rocx" / "languagetool"
    return Path(cache_dir).expanduser().resolve()


def _archive_source(archive):
    if archive is None:
        archive = os.environ.get("ROCX_LANGUAGETOOL_ARCHIVE")
    if archive:
        return Path(archive).expanduser()
    return None


def _copy_verified(source, target, deadline=None):
    digest = hashlib.sha256()
    size = 0
    with target.open("xb") as dest:
        while chunk := source.read1(CHUNK_SIZE):
            size += len(chunk)
            if size > ARCHIVE_SIZE:
                break
            if deadline is not None and time.monotonic() >= deadline:
                raise LanguageToolError("LanguageTool download timed out.")
            digest.update(chunk)
            dest.write(chunk)
    if deadline is not None and time.monotonic() >= deadline:
        raise LanguageToolError("LanguageTool download timed out.")
    if size != ARCHIVE_SIZE or digest.hexdigest() != ARCHIVE_SHA256:
        raise LanguageToolError("LanguageTool ZIP failed pinned size/SHA-256 verification.")


def _stage_archive(target, archive=None, offline=False):
    source = _archive_source(archive)
    if source is not None:
        try:
            with source.open("rb") as local:
                _copy_verified(local, target)
        except OSError as error:
            raise LanguageToolError(f"Cannot read or stage LanguageTool ZIP: {error}") from None
        return
    if offline:
        raise LanguageToolError("No cached LanguageTool or offline ZIP; supply --archive ZIP.")
    request = Request(DOWNLOAD_URL, headers={"User-Agent": "Mozilla/5.0 (compatible; rocx)"})
    deadline = time.monotonic() + DOWNLOAD_TIMEOUT
    for retry_available in (True, False):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise LanguageToolError("LanguageTool download timed out.")
        try:
            with urlopen(request, timeout=min(30, remaining)) as response:
                if response.status != 200 or not response.geturl().startswith("https://"):
                    raise LanguageToolError("Expected a complete LanguageTool ZIP over HTTPS.")
                _copy_verified(response, target, deadline)
            return
        except (OSError, HTTPException) as error:
            cause = error.reason if isinstance(error, URLError) else error
            if retry_available and isinstance(cause, TimeoutError) and time.monotonic() < deadline:
                # target is inside prepare's private staging directory. Never
                # resume a partial stream or give the retry a new deadline.
                target.unlink(missing_ok=True)
                print(f"LanguageTool {VERSION} download timed out; retrying once.", file=sys.stderr)
                continue
            raise LanguageToolError(
                f"Cannot download LanguageTool {VERSION}: {error}. Supply --archive ZIP to install offline."
            ) from None


def _complete(dist):
    try:
        return (
            dist.is_dir()
            and (dist / _MARKER).read_text(encoding="ascii") == ARCHIVE_SHA256
            and (dist / _JAR).is_file()
            and (dist / "libs" / "languagetool-core.jar").is_file()
        )
    except (OSError, UnicodeError):
        return False


def _extract(archive, staging):
    # Only reached after exact SHA-256 verification. Reject unexpected paths
    # rather than letting extractall silently rewrite them.
    with ZipFile(archive) as zipped:
        for member in zipped.infolist():
            path = PurePosixPath(member.filename)
            kind = stat.S_IFMT(member.external_attr >> 16)
            if (
                not path.parts or path.parts[0] != DIST_NAME or ".." in path.parts
                or "\\" in member.filename or ":" in member.filename
                or kind not in (0, stat.S_IFREG, stat.S_IFDIR)
            ):
                raise LanguageToolError("Unexpected entry in the LanguageTool ZIP.")
        zipped.extractall(staging)


def prepare(cache_dir=None, *, archive=None, offline=False):
    """Return the installed directory, installing from a verified ZIP if absent."""
    root = _cache_root(cache_dir)
    dist = root / DIST_NAME
    if _complete(dist):
        return dist
    if dist.exists() or dist.is_symlink():
        raise LanguageToolError(f"Invalid LanguageTool cache; remove {dist} and run prepare again.")
    try:
        root.mkdir(mode=0o700, parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix=".rocx-lt-", dir=root) as temporary:
            staging = Path(temporary)
            zipped = staging / "upstream.zip"
            _stage_archive(zipped, archive, offline)
            _extract(zipped, staging)
            extracted = staging / DIST_NAME
            (extracted / _MARKER).write_text(ARCHIVE_SHA256, encoding="ascii")
            if not _complete(extracted):
                raise LanguageToolError("LanguageTool ZIP is missing the expected runtime layout.")
            try:
                extracted.rename(dist)
            except OSError:
                if not _complete(dist):  # Another prepare may have published first.
                    raise
    except (OSError, BadZipFile) as error:
        raise LanguageToolError(f"Cannot install LanguageTool: {error}") from None
    return dist


def serve(port, cache_dir=None, *, archive=None, offline=False):
    """Install if needed, then exec the upstream server on IPv4 loopback."""
    java = shutil.which("java")
    if not java:
        raise LanguageToolError("Install Java 17 or newer and put java on PATH.")
    config = SERVICE / "server.properties"
    logging = SERVICE / "logback.xml"
    if not config.is_file() or not logging.is_file():
        raise LanguageToolError("Missing services/languagetool server configuration.")
    dist = prepare(cache_dir, archive=archive, offline=offline)
    java = os.path.abspath(java)
    env = os.environ.copy()
    for name in ("JDK_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS"):
        env.pop(name, None)  # Do not allow implicit agents or logging flags.
    # Upstream HTTPServer.main binds to localhost unless --public is passed.
    # Only the isolated container entrypoint uses --public.
    args = [
        java, "-Xmx768m", "-XX:ActiveProcessorCount=2",
        "-XX:-CreateCoredumpOnCrash", f"-XX:ErrorFile={os.devnull}",
        "-Djava.net.preferIPv4Stack=true", "-Dotel.sdk.disabled=true",
        f"-Dlogback.configurationFile={logging}",
        "-cp", str(dist / _JAR), "org.languagetool.server.HTTPServer",
        "--config", str(config), "--notLogIP", "--port", str(port),
    ]
    try:
        os.execve(java, args, env)
    except OSError as error:
        raise LanguageToolError(f"Cannot start the LanguageTool HTTPServer: {error}") from None


def _port(value):
    try:
        port = int(value)
        if 1 <= port <= 65535:
            return port
    except ValueError:
        pass
    raise argparse.ArgumentTypeError("port must be an integer from 1 to 65535")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    setup = commands.add_parser("prepare", help="Verify and install into the user cache.")
    server = commands.add_parser("serve", help="Run the standalone HTTPServer in the foreground.")
    server.add_argument("--port", required=True, type=_port)
    for command in (setup, server):
        command.add_argument("--cache-dir", type=Path)
        command.add_argument("--archive", type=Path, help="Use a local copy of the upstream ZIP.")
        command.add_argument("--offline", action="store_true", help="Never download.")
    args = parser.parse_args(argv)
    try:
        if args.command == "serve":
            serve(args.port, args.cache_dir, archive=args.archive, offline=args.offline)
        else:
            print(prepare(args.cache_dir, archive=args.archive, offline=args.offline))
    except LanguageToolError as error:
        print(str(error), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
