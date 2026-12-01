"""Create a draft Forgejo release from a qualified workflow artifact."""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import quote, urlencode
from urllib.request import HTTPRedirectHandler, Request, build_opener
from uuid import uuid4

from check_release import release_versions


class NoRedirects(HTTPRedirectHandler):
    """Do not send the job credential to a redirected host."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def assets_for(directory: Path, tag: str) -> list[Path]:
    version = tag[1:]
    assets = [
        directory / name
        for name in (
            f"rocx-{version}.crate",
            f"rocx-{version}.tar.gz",
            f"rocx-docx-{version}.tgz",
            "provenance.json",
        )
    ]
    wheels = sorted(directory.glob(f"rocx-{version}-*.whl"))
    if len(wheels) != 1:
        raise ValueError("expected exactly one qualified Linux wheel")
    assets.extend(wheels)
    if any(not path.is_file() or path.is_symlink() for path in assets):
        raise ValueError("the qualified artifact set is incomplete")
    report = json.loads(assets[3].read_text(encoding="utf-8"))
    tarball = assets[2]
    digest = hashlib.file_digest
    with tarball.open("rb") as stream:
        if (
            report["status"] != "qualified"
            or report["tarball"]["name"] != tarball.name
            or report["tarball"]["sha256"] != digest(stream, "sha256").hexdigest()
        ):
            raise ValueError("npm tarball does not match its qualification report")
    return assets


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], text=True).strip()


def main() -> None:
    tag = os.environ["RELEASE_TAG"]
    if (
        os.environ.get("GITHUB_EVENT_NAME") != "workflow_dispatch"
        or os.environ.get("GITHUB_REF") != "refs/heads/main"
        or os.environ.get("GITHUB_REPOSITORY") != "reinder/rocx"
        or not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag)
    ):
        raise SystemExit("draft staging requires an explicit version tag from reinder/rocx main")
    head = git("rev-parse", "HEAD")
    if git("rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}") != head:
        raise SystemExit("the requested tag is not at the qualified commit")
    release_versions(Path.cwd(), tag)
    assets = assets_for(Path("dist"), tag)
    base = os.environ["GITHUB_API_URL"].rstrip("/") + "/repos/reinder/rocx/releases"
    token = os.environ["FORGEJO_TOKEN"]
    opener = build_opener(NoRedirects)

    def request(method: str, suffix: str = "", data: bytes | None = None,
                content_type: str = "application/json"):
        req = Request(
            base + suffix,
            data=data,
            method=method,
            headers={"Authorization": f"token {token}", "Content-Type": content_type},
        )
        with opener.open(req, timeout=180) as response:
            return json.load(response)

    try:
        request("GET", f"/tags/{quote(tag, safe='')}")
    except HTTPError as error:
        if error.code != 404:
            raise
    else:
        raise SystemExit("a Forgejo release already exists for this tag; refusing to overwrite")

    release = request("POST", data=json.dumps({
        "tag_name": tag,
        "target_commitish": head,
        "name": tag,
        "body": "Qualified on the Forgejo Linux runner. This wheel is not the public manylinux/macOS/Windows release set.",
        "draft": True,
    }).encode())
    release_id = int(release["id"])
    for path in assets:
        boundary = f"rocx-{uuid4().hex}"
        payload = (
            f"--{boundary}\r\nContent-Disposition: form-data; name=\"attachment\"; filename=\"{path.name}\"\r\n"
            "Content-Type: application/octet-stream\r\n\r\n"
        ).encode() + path.read_bytes() + f"\r\n--{boundary}--\r\n".encode()
        request(
            "POST",
            f"/{release_id}/assets?{urlencode({'name': path.name})}",
            payload,
            f"multipart/form-data; boundary={boundary}",
        )
    print(f"Staged draft Forgejo release {tag} with {len(assets)} qualified assets")


if __name__ == "__main__":
    main()
