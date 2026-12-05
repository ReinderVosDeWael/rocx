"""Disposable schemas in an explicitly provisioned PostgreSQL test database."""

from contextlib import contextmanager
import os
import re
from unittest import SkipTest
from uuid import uuid4

MANAGED_SCHEMA_ENV = "ROCX_TEST_MANAGED_SCHEMA"


@contextmanager
def owned_library(source):
    """Provision a schema whose lifetime belongs to this process."""
    import psycopg
    from psycopg import sql
    from psycopg.conninfo import conninfo_to_dict, make_conninfo

    if not conninfo_to_dict(source).get("dbname"):
        raise ValueError("ROCX_TEST_DATABASE_URL must explicitly name a dedicated test database.")

    schema = f"rocx_test_{uuid4().hex}"
    scoped = make_conninfo(source, options=f"-csearch_path={schema}", application_name=schema)
    # Separate admin connections avoid inheriting the child's transaction or
    # search path, and bound connection establishment and SQL/lock waits.
    admin_dsn = make_conninfo(source, connect_timeout=5,
                             options="-cstatement_timeout=5000 -clock_timeout=5000")
    with psycopg.connect(admin_dsn, autocommit=True) as admin:
        admin.execute(sql.SQL("CREATE SCHEMA {}").format(sql.Identifier(schema)))
    try:
        yield scoped, schema
    finally:
        try:
            with psycopg.connect(admin_dsn, autocommit=True) as admin:
                # PostgreSQL may retain a killed client's backend while it
                # waits on a lock. End only sessions tagged with our schema
                # in this test database, under the same test role.
                admin.execute(
                    """SELECT pg_terminate_backend(pid, 1000)
                       FROM pg_stat_activity
                       WHERE datname = current_database() AND usename = current_user
                         AND application_name = %s AND pid <> pg_backend_pid()""",
                    (schema,),
                )
                admin.execute(sql.SQL("DROP SCHEMA IF EXISTS {} CASCADE").format(sql.Identifier(schema)))
        except psycopg.Error as error:
            raise RuntimeError(f"Could not drop test schema {schema} in ROCX_TEST_DATABASE_URL") from error


@contextmanager
def temporary_library():
    """Use a supervisor-owned schema or provision one for a standalone test.

    ROCX_TEST_DATABASE_URL must name a dedicated test database. The normal
    application DSN is never used as a fallback.
    """
    source = os.environ.get("ROCX_TEST_DATABASE_URL")
    if source is None:
        raise SkipTest("Set ROCX_TEST_DATABASE_URL to a dedicated PostgreSQL test database.")
    if schema := os.environ.get(MANAGED_SCHEMA_ENV):
        from psycopg.conninfo import conninfo_to_dict

        options = conninfo_to_dict(source)
        if (not re.fullmatch(r"rocx_test_[0-9a-f]{32}", schema) or not options.get("dbname")
                or options.get("options") != f"-csearch_path={schema}"
                or options.get("application_name") != schema):
            raise ValueError("Invalid supervised test schema or ROCX_TEST_DATABASE_URL.")
        # Environment is never authority to drop a schema. The process that
        # successfully created the schema retains all teardown responsibility.
        yield source
    else:
        with owned_library(source) as (scoped, _):
            yield scoped
