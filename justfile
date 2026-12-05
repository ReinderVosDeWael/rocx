# Start the local document editor. Reuse an installed python-docx when possible.
demo port="8000":
    #!/usr/bin/env bash
    set -eu
    npm --prefix javascript/editor-demo ci --no-audit --no-fund
    npm --prefix javascript/editor-demo run build
    for python in .venv/bin/python python3 target/editor-demo-venv/bin/python; do
        if "$python" -c 'import docx; assert docx.__version__ == "1.2.0"' 2>/dev/null; then
            exec "$python" tools/serve_editor_demo.py --port "{{port}}"
        fi
    done
    python3 -m venv target/editor-demo-venv
    target/editor-demo-venv/bin/python -m pip install 'python-docx==1.2.0'
    exec target/editor-demo-venv/bin/python tools/serve_editor_demo.py --port "{{port}}"

# Run the separate Wasm renderer fixture viewer.
layout-demo port="8000":
    python3 tools/serve_layout_demo.py --port "{{port}}"
