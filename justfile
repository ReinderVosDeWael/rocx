# Build and serve the experimental Wasm renderer on localhost.
renderer port="8000":
    python3 tools/serve_layout_demo.py --port {{quote(port)}}
