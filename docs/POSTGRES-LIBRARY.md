# PostgreSQL document library

The web editor stores immutable DOCX bytes, revision metadata and save
receipts in PostgreSQL. `rocx-core` remains a programmatic document editor:
it does not require a database. The library belongs to the single-user web
service; configuring PostgreSQL does not add user accounts or sharing.

## Connect

- **New local database:** follow the Compose commands in the source checkout's README.
  Use two different passwords and keep them in your local configuration.
  The service initializes the `rocx` role on the first run of an empty
  `rocx-postgres` volume. Changing an environment variable later does not
  change a role's password. Use PostgreSQL role management to rotate it.
- **Existing PostgreSQL:** give the editor a dedicated database or schema
  and a login that can create its library tables and read and write them.
  Set `ROCX_DATABASE_URL` on the editor process, not in Vite or the browser.
  It accepts a PostgreSQL connection string; URL-encode credentials when
  using URI form. Use PostgreSQL TLS settings for a remote connection.
- **Port already in use:** set `ROCX_POSTGRES_PORT` before launching Compose
  and use that port in `ROCX_DATABASE_URL`. Compose binds to loopback by
  default. `docker compose stop postgres` keeps the data volume.

The site can open, edit and download documents without PostgreSQL. Durable
Save requires a successful database transaction; an unavailable library
does not fall back to a local file. Back up the database with PostgreSQL
tools such as `pg_dump`. For libraries created by the previous development
version, use the [one-time import](LIBRARY-MIGRATION.md).

## Verify

`ROCX_TEST_DATABASE_URL` is **separate** from the editor's database URL.
Point it at a disposable test database where the test role can create and
drop schemas. Do not use your working document database. With the native
binding, python-docx and PostgreSQL driver installed, run:

```sh
.venv/bin/python -m unittest tools.tests.test_webapp_library tools.tests.test_webapp_library_http
just check-editor
```

The storage checks cover retry receipts, competing saves and recovery of
the exact original/edited bytes. The Firefox checks save, restart the
editor, reopen a revision and exercise two conflicting browser tabs.
