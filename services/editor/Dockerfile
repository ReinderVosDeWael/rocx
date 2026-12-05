# syntax=docker/dockerfile:1
# Consume the same native archive delivered to non-container installs.
FROM node:26.13.1-trixie-slim
ADD target/rocx-editor.tar /opt/
WORKDIR /opt/rocx-editor
RUN test -x ./start-editor && test -x ./bin/rocx-web \
    && ! command -v python && ! command -v python3 && ! command -v uv \
    && ! command -v java && ! command -v cargo
USER node
ENTRYPOINT ["/opt/rocx-editor/start-editor"]
CMD ["--port", "8000"]
