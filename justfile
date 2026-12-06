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

# Start the native editor and its text adapters, but never provision Java.
demo port="8000": _build-editor
    #!/bin/sh
    set -eu
    export ROCX_LANGUAGETOOL_URL="${ROCX_LANGUAGETOOL_URL:-http://127.0.0.1:8081}"
    exec node tools/run-editor-stack.mjs --editor-services --port "{{port}}" \
        -- cargo run --locked --release -p rocx-web --bin rocx-web --

# Compatibility spelling for the same native editor.
alias demo-core := demo

# Developer convenience: supervise both independent services on this machine.
dev-stack port="8000": _build-editor
    exec node tools/run-editor-stack.mjs --editor-services --port "{{port}}" \
        -- cargo run --locked --release -p rocx-web --bin rocx-web --

# Verify the real editor journeys, including a preserving DOCX download (Firefox + geckodriver).
check-editor: _build-editor language-tools
    #!/bin/sh
    set -eu
    target="${CARGO_TARGET_DIR:-target}"
    cargo build --locked --release -p rocx-web --bin rocx-web --target-dir "$target"
    ROCX_TEST_NATIVE_EDITOR="$target/release/rocx-web" \
        uv run --locked --extra interop --extra library python tools/check_editor_browser.py --core

# Run the separate Wasm renderer fixture viewer.
layout-demo port="8000":
    node tools/serve_layout_demo.mjs --port "{{port}}"
