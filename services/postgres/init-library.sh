#!/bin/sh
# Executed by the upstream postgres image only when the data volume is empty.
(
  set -eu
  : "${ROCX_POSTGRES_PASSWORD:?Set the password for the rocx application role before starting PostgreSQL}"
  psql --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" --set ON_ERROR_STOP=1 <<'SQL'
\getenv app_password ROCX_POSTGRES_PASSWORD
CREATE ROLE rocx LOGIN PASSWORD :'app_password';
GRANT CONNECT ON DATABASE rocx TO rocx;
GRANT USAGE, CREATE ON SCHEMA public TO rocx;
SQL
)
