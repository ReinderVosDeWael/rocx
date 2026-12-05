# PostgreSQL document library

The Compose service and CI use PostgreSQL 19. The web editor stores immutable DOCX bytes, revision metadata and save
receipts in PostgreSQL. `rocx-core` remains a programmatic document editor:
it does not require a database. The library belongs to the single-user web
service; configuring PostgreSQL does not add user accounts or sharing.

## Connect

- **New local database:** follow the Compose commands in the source checkout's README.
  Use two different passwords and keep them in your local configuration.
  The service initializes the `rocx` role on the first run of an empty
  `rocx-postgres19` volume. Changing an environment variable later does not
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

Sustained database contention can return `503` without confirming a save.
The editor retains the attempt so **Retry save** sends the same request ID and
payload. A committed attempt then returns its existing durable receipt,
not a second saved document or revision.

### Upgrading a PostgreSQL 16 Compose library

Before switching checkouts, stop the editor and dump the old database while
the PostgreSQL 16 service is running. Use a private backup file:

```sh
(umask 077; docker compose exec -T postgres pg_dump -U rocx -d rocx \
  --format=custom --no-owner --no-acl > rocx-pg16.dump)
```

Stop the old service without removing its volume. The PostgreSQL 19 Compose
configuration uses a **new** volume mounted at `/var/lib/postgresql`; it
does not open or modify the PostgreSQL 16 data directory. Start the new
service, then restore into its fresh database **before starting the editor**:

```sh
docker compose up -d --wait postgres
docker compose exec -T postgres pg_restore -U rocx -d rocx \
  --no-owner --no-acl --single-transaction --exit-on-error < rocx-pg16.dump
```

Reopen a saved document and verify its downloads before retiring the old
volume and backup. See the [tested 16.15 to 19.0 upgrade](POSTGRES19-QUALIFICATION.md)
for an executable replay covering exact DOCX recovery and retry receipts.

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
