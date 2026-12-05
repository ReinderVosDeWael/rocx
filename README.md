# rocx

rocx has two entry points: a local **web editor** for people working on a
document, and **[rocx-core](crates/rocx-core)** for programs that create,
inspect, and edit Word `.docx` files in Rust, Python, or JavaScript. The
programmatic editor can target an existing document without rebuilding it
from the text shown on screen.

[Install and write your first DOCX](https://reindervosdewael.github.io/rocx/getting-started/) ·
[Feature guides](https://reindervosdewael.github.io/rocx/) · [Compatibility](COMPATIBILITY.md)

API: [Rust](https://reindervosdewael.github.io/rocx/api/rust/rocx/) ·
[Python](https://reindervosdewael.github.io/rocx/api/python/) ·
[JavaScript](https://reindervosdewael.github.io/rocx/javascript/) (Node/browser tarball, not on npm).

## Try the document editor

Run `just demo` from the checkout and open **http://127.0.0.1:8000/**.
Click the proposal and type directly on the page. Try splitting a paragraph
with Enter, undoing it, and downloading the edited DOCX. You can also open
a DOCX as body text. Downloads from this workspace are new DOCX copies;
they do not preserve the original's formatting, headers or drawings.
The launcher uses Node.js and npm to build the Svelte 5 interface. With `uv`
and Rust/Cargo installed, it also builds the checkout's native document
engine. Otherwise it uses Python 3 with `venv` and `python-docx` for the text
workspace. Press Ctrl-C to stop.

**LanguageTool is a separate microservice.** The Svelte client requests a
check from the editor, which calls the service over HTTP. Neither the
browser nor the editor bundle includes Java, Wasm, or LanguageTool
dictionaries. Set `ROCX_LANGUAGETOOL_URL` on the editor server to use an
existing service. See [separate service and editor setup](docs/EDITOR-BUNDLE.md).

For the separate Wasm renderer fixture viewer, run `just layout-demo`
([build prerequisites](javascript/experimental-layout/demo/README.md#build-and-serve)).

### Try a reviewed rewrite

Select a passage within one paragraph, open the rewrite tool, enter an
instruction, and generate a suggestion. Compare the original and proposed
text. Reject leaves the document alone; Accept replaces the passage and can
be undone. The default mode is an offline example for trying the review
workflow, not a language model. For example, select “At the end of the
pilot” in the sample's last paragraph; the offline rule proposes “After the
pilot”. It leaves unmatched phrases unchanged.

To try a model, configure an OpenAI-compatible chat completions service on
the machine running `just demo`:

```sh
export ROCX_AI_BASE_URL='http://127.0.0.1:8080/v1'
export ROCX_AI_MODEL='your-served-model'
# Set ROCX_AI_API_KEY in the server environment if your service requires it.
just demo
```

Generating a suggestion sends the selected passage and your instruction to
that service. The key stays on the server. See the
[product plan](docs/WEB-EDITOR-PLAN.md) for the path from this local prototype
to a durable workspace.

### Apply an already-reviewed edit with rocx-core

For a programmatic edit that needs to preserve the existing package, see the
[Rust replacement example](crates/rocx-core/examples/reviewed_replacement.rs).
It takes the digest recorded during review, the original body block and
Unicode scalar range, the expected text, and its replacement. It checks the
source and writes to a new file. An independent fixture verifies that a
change inside one eligible paragraph leaves its header, unrelated bold text
and non-main ZIP payloads intact.

For the webapp with the native binding built from this checkout, run
`just demo-core` (requires `uv`, Rust/Cargo, and Node.js). It uses the pinned
Python version and package lock. Open a DOCX and choose its preserving
review mode. Select a passage in one eligible body paragraph, preview a
replacement, accept it, then download that revision. The text-copy workspace
and the preserving review have independent drafts; changes typed into the
text copy do not alter the uploaded file.

**Type into the DOCX itself:** choose **Format & review DOCX**, focus a
supported body paragraph and choose **Edit paragraph** (or double-click it).
Type in the paragraph, then **Apply** to commit the change or **Cancel** to
leave the DOCX untouched. The edit is bound to the paragraph you selected;
if that revision changes, the editor retains the draft instead of applying
it elsewhere. This first writing mode edits one paragraph at a time. Undo
works within the draft while typing and on the committed revision after
Apply. Use **Save** to keep it across a restart.

**Save and reopen.** In the DOCX formatting workspace, save the current
revision to the local document library. Later, choose it from saved documents
to resume with the same DOCX bytes, even after restarting the server. The
uploaded original remains available separately. Saving does not include
unaccepted suggestions or changes in the separate text-copy workspace.
If another tab saves a newer revision first, keep or download your current
work before reopening the newest version; the editor does not merge the two.

The document library uses **PostgreSQL**. Set `ROCX_DATABASE_URL` on the
editor server to connect an existing database, or use the included Compose
service. For a new local installation:

```sh
export ROCX_POSTGRES_ADMIN_PASSWORD="$(openssl rand -hex 24)"
export ROCX_POSTGRES_PASSWORD="$(openssl rand -hex 24)"
docker compose up -d --wait postgres
export ROCX_DATABASE_URL="postgresql://rocx:${ROCX_POSTGRES_PASSWORD}@127.0.0.1:5432/rocx"
just demo-core
```

Keep those credentials for subsequent runs. The database has a persistent
volume; the editor uses the `rocx` application role, not the administrator.
See [PostgreSQL setup](docs/POSTGRES-LIBRARY.md) for existing installations,
tests, and migration. Without a database you can still edit and download
DOCX files, but not save them to the library.

With Firefox and geckodriver installed, `just check-editor` runs the browser
journeys and checks the downloaded files independently with python-docx.

## Example

Rust:

```rust
use rocx::{Document, Error, Paragraph, RunFormat, Section, TextRun};

async fn write_report() -> Result<(), Error> {
    let title = TextRun::new("Hello, world!")
        .with_format(RunFormat::default().with_bold(true));
    let document = Document::new(vec![
        Section::new(vec![Paragraph::from_children(vec![title.into()]).into()]).into(),
    ]);
    document.resolve().await?.save("report.docx")
}
```

Python:

```python
import asyncio
from rocx.declarative import Document, Paragraph, Section, TextRun

async def main():
    document = Document([Section(children=[Paragraph(children=[
        TextRun(text="Hello, world!", bold=True),
    ])])])
    await document.save("report.docx")

asyncio.run(main())
```

JavaScript (Node ESM):

```javascript
import { writeFile } from "node:fs/promises";
import { declarative as d, generateDocx } from "rocx-docx";

const document = d.Document([d.Section([
  d.Paragraph([d.TextRun("Hello, world!", { format: { bold: true } })]),
])]);
await writeFile("report.docx", await generateDocx(document));
```

## Project information

- [Create and edit DOCX files from an MCP client](docs/MCP.md)

- [Migration guide](docs/MIGRATION.md)
- [Changelog](CHANGELOG.md)
- [Visual catalog](https://reindervosdewael.github.io/rocx/catalog/)
- [Runnable branded-report example](https://reindervosdewael.github.io/rocx/branded-report/)
- [License](LICENSE)

- [Contributing](CONTRIBUTING.md)
