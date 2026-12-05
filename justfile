# Build the experimental DOCX editor and serve it on localhost.
demo port="8000":
    python3 tools/serve_layout_demo.py --port "{{port}}"
