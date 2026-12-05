# Compile the Svelte app shared by both launch modes.
_build-editor:
    npm --prefix javascript/editor-demo ci --ignore-scripts --no-audit --no-fund
    npm --prefix javascript/editor-demo run build

# Prepare the standalone proofreading service (not required on an editor host).
language-tools:
    node tools/languagetool-runtime.mjs prepare

# Run only the LanguageTool microservice.
language-service port="8081":
    exec node tools/languagetool-runtime.mjs serve --port "{{port}}"

# Build the editor only. LanguageTool is a separately deployed service.
bundle-editor output="target/rocx-editor.tar": _build-editor
    python3 tools/bundle_editor.py "{{output}}"

# Start the editor, building the preserving core when uv and Cargo are installed.
demo port="8000": _build-editor
    #!/usr/bin/env bash
    set -eu
    if command -v uv >/dev/null && command -v cargo >/dev/null; then
        exec uv run --locked --extra interop --extra library python tools/serve_editor_demo.py --port "{{port}}"
    elif command -v uv >/dev/null; then
        uv sync --locked --no-install-project --extra interop --extra library
        exec uv run --no-sync python tools/serve_editor_demo.py --port "{{port}}"
    fi
    fallback=
    for python in .venv/bin/python python3 target/editor-demo-venv/bin/python; do
        if "$python" -c 'import docx; assert docx.__version__ == "1.2.0"' 2>/dev/null; then
            fallback=${fallback:-$python}
            if [ -z "${ROCX_DATABASE_URL:-}" ] || "$python" -c 'import psycopg' 2>/dev/null; then
                exec "$python" tools/serve_editor_demo.py --port "{{port}}"
            fi
        fi
    done
    # The editor reports driver installation guidance if the fallback lacks it.
    if [ -n "$fallback" ]; then
        exec "$fallback" tools/serve_editor_demo.py --port "{{port}}"
    fi
    python3 -m venv target/editor-demo-venv
    target/editor-demo-venv/bin/python -m pip install 'python-docx==1.2.0'
    exec target/editor-demo-venv/bin/python tools/serve_editor_demo.py --port "{{port}}"

# Start the editor with the locked, checkout-built native DOCX editing core.
demo-core port="8000": _build-editor
    uv run --locked --extra interop --extra library python tools/serve_editor_demo.py --port "{{port}}"

# Developer convenience: supervise both independent services on this machine.
dev-stack port="8000": _build-editor
    uv run --locked --extra interop --extra library python tools/run_editor_stack.py --port "{{port}}"

# Verify the real editor journeys, including a preserving DOCX download (Firefox + geckodriver).
check-editor: _build-editor language-tools
    uv run --locked --extra interop --extra library python tools/check_editor_browser.py --core

# Run the separate Wasm renderer fixture viewer.
layout-demo port="8000":
    node tools/serve_layout_demo.mjs --port "{{port}}"
