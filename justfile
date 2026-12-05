# Compile the Svelte app shared by both launch modes.
_build-editor:
    npm --prefix javascript/editor-demo ci --no-audit --no-fund
    npm --prefix javascript/editor-demo run build

# Start the editor, building the preserving core when uv and Cargo are installed.
demo port="8000": _build-editor
    #!/usr/bin/env bash
    set -eu
    if command -v uv >/dev/null && command -v cargo >/dev/null; then
        exec uv run --locked --extra interop python tools/serve_editor_demo.py --port "{{port}}"
    fi
    for python in .venv/bin/python python3 target/editor-demo-venv/bin/python; do
        if "$python" -c 'import docx; assert docx.__version__ == "1.2.0"' 2>/dev/null; then
            exec "$python" tools/serve_editor_demo.py --port "{{port}}"
        fi
    done
    python3 -m venv target/editor-demo-venv
    target/editor-demo-venv/bin/python -m pip install 'python-docx==1.2.0'
    exec target/editor-demo-venv/bin/python tools/serve_editor_demo.py --port "{{port}}"

# Start the editor with the locked, checkout-built native DOCX editing core.
demo-core port="8000": _build-editor
    uv run --locked --extra interop python tools/serve_editor_demo.py --port "{{port}}"

# Verify the real editor journeys, including a preserving DOCX download (Firefox + geckodriver).
check-editor: _build-editor
    uv run --locked --extra interop python tools/check_editor_browser.py --core

# Run the separate Wasm renderer fixture viewer.
layout-demo port="8000":
    python3 tools/serve_layout_demo.py --port "{{port}}"
