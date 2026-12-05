"""Disposable schemas in an explicitly provisioned PostgreSQL test database."""

from contextlib import contextmanager
import os
from unittest import SkipTest
from uuid import uuid4


@contextmanager
def temporary_library():
    """Yield a PostgreSQL DSN isolated to a fresh schema, then drop the schema.

    ROCX_TEST_DATABASE_URL must refer to a dedicated test database and a role
    that can create schemas. Never point it at a developer or production
    library. The normal application DSN is never used as a fallback.
    """
    source = os.environ.get("ROCX_TEST_DATABASE_URL")
    if source is None:
        raise SkipTest("Set ROCX_TEST_DATABASE_URL to a dedicated PostgreSQL test database.")

    import psycopg
    from psycopg import sql
    from psycopg.conninfo import conninfo_to_dict, make_conninfo

    if not conninfo_to_dict(source).get("dbname"):
        raise ValueError("ROCX_TEST_DATABASE_URL must explicitly name a dedicated test database.")

    schema = f"rocx_test_{uuid4().hex}"
    scoped = make_conninfo(source, options=f"-csearch_path={schema}", application_name=schema)
    # Keep setup/cleanup on a separate connection so a failed test transaction
    # does not prevent the schema from being removed.
    with psycopg.connect(source, autocommit=True) as admin:
        admin.execute(sql.SQL("CREATE SCHEMA {}").format(sql.Identifier(schema)))
        try:
            yield scoped
        finally:
            admin.execute(sql.SQL("DROP SCHEMA {} CASCADE").format(sql.Identifier(schema)))
