# Contributing

With Cargo, `rustfmt`, Clippy, and `uv` installed, enable the optional
pre-commit hooks once per clone:

```sh
uv tool install prek
prek install
```

[prek](https://prek.j178.dev/) temporarily sets aside unstaged changes to
tracked files when running the hooks:

- **rustfmt** checks formatting before each commit. Run `cargo fmt` and stage
  the intended fixes if it fails.
- **Clippy** runs on Rust source or Cargo manifest/lockfile changes. It checks
  the native Cargo workspace with all features and all Cargo targets, treating
  warnings as errors. `uv` makes the Python version from `.python-version`
  available to PyO3 without syncing project dependencies. This does not replace
  the separate Wasm Clippy checks for the JavaScript crates in CI.
- **Ruff** checks only selected Python sources and stubs, normally the staged
  files. It uses a pinned version via `uvx` and checks Pyflakes rules
  `F63`, `F7`, and `F82` (e.g. invalid control flow and undefined names),
  without formatting or fixing files.

Run all hooks against tracked files with `prek run --all-files`. CI also
checks Rust formatting and runs Clippy.

[Tests](tests/README.md) · [Documentation builds](docs/DOCUMENTATION.md) · [Module map](docs/MODULES.md) · [OOXML reference](docs/OOXML.md) · [Release guide](docs/RELEASING.md)
