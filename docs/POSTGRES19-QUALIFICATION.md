# PostgreSQL 16 → 19 library qualification

## Local result

Passed on PostgreSQL 16.15 → 19.0 (Docker Engine 29.6.0, Compose 5.1.4).
Both servers authenticated the editor over loopback as `rocx` without
superuser, role-creation, database-creation, replication, or bypass-RLS
privileges. The restore recovered the uploaded original and accepted DOCX
byte-for-byte; python-docx independently verified the edited body and retained
header. Retrying the restored receipt returned the same revision without
inserting another one, and the next save advanced the head. A fresh 19
container on the same named `/var/lib/postgresql` volume reopened that head
and returned both expected DOCX downloads. The 17 library/storage HTTP tests
also passed against a separate database in the disposable 19 service.

| Image | Manifest digest |
| --- | --- |
| `postgres:16-alpine` | `sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea` |
| `postgres:19-alpine` | `sha256:cac45fb483caee3668946088a1c0532db89d5285c28dbfeac889b4068296e06f` |

The replay uses the README's password generation, `up -d --wait postgres`,
and loopback URI (with an assigned port instead of 5432). It runs the
[upgrade guide](POSTGRES-LIBRARY.md#upgrading-a-postgresql-16-compose-library)'s
`pg_dump` / `pg_restore` commands with the same flags, passing the custom-format
archive in memory rather than writing `rocx-pg16.dump`. The editor is stopped
before dumping, and the restored editor is not started until after restore.
The qualification starts the same editor server as `just demo-core` via the
existing Python environment; it does not rerun the frontend/native build or
exercise the browser UI.

## Replay

Replay from the source checkout with Docker Compose and the existing editor
Python environment (`.venv`, with the native binding, python-docx and psycopg).
This uses fresh, randomly named Compose projects, Docker-assigned loopback
ports, and generated passwords that are not printed. The Docker default
bridge avoids creating project networks. The source override uses the 16
image and its `/var/lib/postgresql/data` volume layout; the destination uses
the current checkout's Compose service and mount, overriding only its network
mode. Only the disposable projects are removed.

```sh
awk '/^```python$/{body=1;next} /^```$/{if(body)exit} body' \
  docs/POSTGRES19-QUALIFICATION.md | PYTHONDONTWRITEBYTECODE=1 .venv/bin/python -
```

```python
from hashlib import sha256
from io import BytesIO
import json
import os
import subprocess
import sys
from uuid import uuid4

import psycopg
from docx import Document
from tools.tests.test_webapp_library_http import LibraryHTTPTests

env = {k: v for k, v in os.environ.items() if not k.startswith("COMPOSE_")}
for key in ("ROCX_POSTGRES_ADMIN_PASSWORD", "ROCX_POSTGRES_PASSWORD"):
    env[key] = subprocess.check_output(["openssl", "rand", "-hex", "24"], text=True).strip()
env["ROCX_POSTGRES_PORT"] = "0"
os.environ.update(ROCX_AI_BASE_URL="", ROCX_AI_MODEL="", ROCX_AI_API_KEY="")
prefix = f"rocxpgqual{uuid4().hex[:12]}"
overrides = {
    "16": """
services:
  postgres:
    image: postgres:16-alpine
    network_mode: bridge
    volumes: !override
      - rocx-postgres:/var/lib/postgresql/data
      - ./services/postgres/init-library.sh:/docker-entrypoint-initdb.d/10-library.sh:ro
volumes:
  rocx-postgres:
""",
    "19": """
services:
  postgres:
    network_mode: bridge
""",
}


def compose(major, *args, archive=None):
    cmd = ["docker", "compose", "-p", prefix + major, "-f", "compose.yaml", "-f", "-", *args]
    if archive is not None:
        # stdin is occupied by the archive: exec against the already running
        # project using its committed Compose file, no override needed.
        cmd = ["docker", "compose", "-p", prefix + major, "-f", "compose.yaml", *args]
    return subprocess.check_output(cmd, env=env, input=(
        overrides[major].encode() if archive is None else archive
    ))


def start(major):
    compose(major, "up", "-d", "--wait", "postgres")
    address = compose(major, "port", "postgres", "5432").decode().strip()
    assert address.startswith("127.0.0.1:")
    return f"postgresql://rocx:{env['ROCX_POSTGRES_PASSWORD']}@{address}/rocx"


def identity(major):
    container = compose(major, "ps", "-q", "postgres").decode().strip()
    mounts = json.loads(subprocess.check_output(
        ["docker", "inspect", "--format", "{{json .Mounts}}", container]
    ))
    volumes = [(m["Name"], m["Destination"]) for m in mounts if m["Type"] == "volume"]
    suffix, dest = {
        "16": ("rocx-postgres", "/var/lib/postgresql/data"),
        "19": ("rocx-postgres19", "/var/lib/postgresql"),
    }[major]
    assert volumes == [(prefix + major + "_" + suffix, dest)], volumes
    return container, volumes


def verify_role(dsn, major):
    with psycopg.connect(dsn) as conn:
        version, role, privileged = conn.execute("""
            SELECT current_setting('server_version'), current_user,
                   rolsuper OR rolcreaterole OR rolcreatedb OR rolreplication OR rolbypassrls
            FROM pg_roles WHERE rolname = current_user
        """).fetchone()
    assert version.startswith(major + ".") and role == "rocx" and not privileged
    print(f"PostgreSQL {version}: authenticated as non-privileged rocx", flush=True)


def check_revision_count(dsn, expected):
    with psycopg.connect(dsn) as conn:
        assert conn.execute("SELECT count(*) FROM revisions").fetchone() == (expected,)


http = LibraryHTTPTests()
try:
    old = start("16")
    identity("16")
    verify_role(old, "16")
    with http.editor_process(old) as port:
        original, model = http.native_open(port)
        base = http.post(port, "library/save", http.save_request(model, "initial"))
        model = http.accept(port, model, http.preview(port, model, "old", "new"))
        update = http.save_request(model, "accepted", base)
        head = http.post(port, "library/save", update)
        edited = http.download(port, model)
        assert edited != original and sha256(edited).hexdigest() == head["sha256"]
    dump = compose("16", "exec", "-T", "postgres", "pg_dump", "-U", "rocx", "-d", "rocx",
                   "--format=custom", "--no-owner", "--no-acl", archive=b"")
    assert dump.startswith(b"PGDMP")
    compose("16", "stop", "postgres")
    new = start("19")
    container, volume = identity("19")
    verify_role(new, "19")
    compose("19", "exec", "-T", "postgres", "pg_restore", "-U", "rocx", "-d", "rocx",
            "--no-owner", "--no-acl", "--single-transaction", "--exit-on-error", archive=dump)

    def reopen(port, saved, expected, body):
        assert http.post(port, "library/list", {}) == {"documents": [saved]}
        opened = http.post(port, "library/open", {"document": saved["document"]})
        assert opened["saved"] == saved
        model = opened["model"]
        assert http.download(port, model, original=True) == original
        recovered = http.download(port, model)
        assert recovered == expected and sha256(recovered).hexdigest() == saved["sha256"]
        doc = Document(BytesIO(recovered))
        assert doc.paragraphs[0].text == body
        assert doc.sections[0].header.paragraphs[0].text == "Keep header."
        return model

    with http.editor_process(new) as port:
        model = reopen(port, head, edited, "🌱 new")
        replay = http.save_request(model, update["requestId"], base)
        assert http.post(port, "library/save", replay) == head
        assert http.post(port, "library/list", {}) == {"documents": [head]}
        check_revision_count(new, 2)
        model = http.accept(port, model, http.preview(port, model, "new", "next"))
        next_head = http.post(port, "library/save", http.save_request(model, "next", head))
        assert next_head["document"] == head["document"]
        assert next_head["revision"] != head["revision"]
        next_bytes = http.download(port, model)
        assert next_bytes != edited and sha256(next_bytes).hexdigest() == next_head["sha256"]
        check_revision_count(new, 3)
    print("PASS: logical restore recovered both DOCX files; receipt replay and next save succeeded", flush=True)
    compose("19", "rm", "-f", "-s", "postgres")
    new = start("19")
    recreated, reused_volume = identity("19")
    assert recreated != container and reused_volume == volume
    verify_role(new, "19")
    with http.editor_process(new) as port:
        reopen(port, next_head, next_bytes, "🌱 next")
    print("PASS: recreated PostgreSQL 19 container on same volume; original and next DOCX matched", flush=True)

    compose("19", "exec", "-T", "postgres", "createdb", "-U", "postgres", "-O", "rocx",
            "rocx_tests", archive=b"")
    subprocess.run([sys.executable, "-m", "unittest", "tools.tests.test_webapp_library",
                    "tools.tests.test_webapp_library_http"], check=True, env={
        **os.environ, "ROCX_TEST_DATABASE_URL": new.removesuffix("/rocx") + "/rocx_tests",
    })
finally:
    try:
        compose("16", "down", "--volumes")
    finally:
        compose("19", "down", "--volumes")
```
