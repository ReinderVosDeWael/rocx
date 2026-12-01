# Releasing

[Forgejo Actions](../.forgejo/workflows/release.yml) qualifies release
candidates and can stage a **draft Forgejo release**. Pushes and historical
tag imports never start this workflow or publish packages.

## Qualify and stage a release

1. Align the Rust, Python and npm versions, including the Python runtime
   version and the root and JavaScript lockfiles. Run
   `python tools/check_release.py --tag vX.Y.Z`.
2. Run local verification, then dispatch **Release qualification** on the
   candidate commit with `stage` off. Confirm the workflow artifact holds
   the tested crate, Linux wheel, source distribution, npm tarball and
   npm qualification report. Qualification requires the official OOXML
   schemas and exercises the installed npm consumer.
3. Once the candidate is on `main`, push the version tag over SSH. Confirm
   the tag points to that exact `main` commit. Never move a published tag.
4. Dispatch the workflow from `main`, supply the existing `vX.Y.Z` tag and
   enable `stage`. This validates the commit and version, then uses the
   repository-scoped job token to create a **draft** release with the same
   qualified assets. It refuses to overwrite an existing release. Review
   the draft before publishing it; a failed upload can leave a partial
   draft that requires manual review.

## External publication

The available Forgejo runner is Debian Linux x86-64. Its wheel is for
qualification on that runner, not a replacement for the public
`manylinux_2_17`, macOS universal2 and Windows build matrix. Do not upload
it to PyPI as the platform release set.

The previous GitHub OIDC bindings for crates.io, npm and PyPI do not
authorize this Forgejo instance. Public registry uploads are not configured
in the Forgejo workflow. To restore them, provision verified platform
builds and independently authorize registry credentials and release
approval rules. Do not copy credentials into the repository or use a
historical tag to test publication. Previously published packages and
GitHub releases are left intact.
