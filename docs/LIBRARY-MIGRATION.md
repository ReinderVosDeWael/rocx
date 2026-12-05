# Import a legacy local document library

This optional, one-time tool is for existing users of the previous local
editor. New installations do not need it. It runs from a source checkout and
is not part of the editor bundle or startup process.

1. Stop the old editor and any other process using the library. Use its
   configured library file (`ROCX_LIBRARY_PATH`, or
   `$XDG_DATA_HOME/rocx/library.sqlite3`, defaulting to
   `~/.local/share/rocx/library.sqlite3`). Keep your original as a backup.
   The input must be a clean, offline database or a consistent offline backup.
   If the tool finds a `-journal`, `-wal`, or `-shm` sidecar, it refuses the
   import. Do not delete sidecars to force an import; close the old editor
   cleanly or use SQLite's backup facility to prepare a standalone copy.
2. Provision a dedicated PostgreSQL database or schema and set
   `ROCX_DATABASE_URL` to the destination used by the new editor. The
   database role must be able to initialize the library tables and restart the
   revision identity (normally the role that owns the library tables). Keep
   the new editor stopped during the import and do not pass the database URL
   on the command line or share it in logs.
3. If the destination has never been used, start the current editor with
   that connection, check that Recent documents loads successfully, and
   stop the editor again. This initializes the tables without saving a
   document. From the checkout, run the offline importer:

   ```sh
   cargo run --locked -p rocx-library --features legacy-import \
     --bin rocx-import-legacy-library -- /path/to/library.sqlite3
   ```

   Building the importer requires a C toolchain and OpenSSL development
   headers. It builds SQLite for the importer only; the editor does not
   include SQLite.

The import preserves every blob and revision, the original document bytes,
heads, IDs, revision order, and save receipts. It verifies source references,
blob sizes and SHA-256 digests, then compares row counts and values before
committing. It does not open or re-encode DOCX files. It never writes, renames,
or deletes the source.

The target's three library tables must all be empty. The tool does not merge or
replace libraries. Failed validation or insertion rolls back the import; fix
the problem and retry against the empty destination. If a connection dropped
at commit and the outcome is unclear, inspect the destination before retrying:
a committed import leaves it nonempty, so a retry refuses to change it.

On success, note the printed counts, start the new editor with the same
PostgreSQL configuration, and check Recent documents. Open a migrated
document and check its original and current downloads. Keep the old library
until you have verified the new copy and made a PostgreSQL backup.

## Verification for developers

Point `ROCX_TEST_DATABASE_URL` at a **dedicated test database** using a role
that can create schemas. The tests provision and remove an isolated schema
per test; they never use `ROCX_DATABASE_URL` as a fallback.

```sh
cargo test --locked -p rocx-library --features legacy-import -- --include-ignored
```

The ignored tests require a live PostgreSQL 19 instance; passing
`--include-ignored` without its configured test database fails rather than
silently skipping the storage and import checks.
