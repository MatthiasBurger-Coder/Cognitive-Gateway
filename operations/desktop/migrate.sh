#!/bin/bash
set -euo pipefail
if [[ ${1:-} == --help || ${1:-} == -h ]]; then
    echo 'Usage: bash /deploy/migrate.sh (inside the desktop PostgreSQL container)'
    exit 0
fi
(( $# == 0 )) || exit 2
export PGUSER=cognitive_gateway PGDATABASE=cognitive_gateway PGHOST=127.0.0.1
runtime=$(cat /run/secrets/runtime)
[[ $runtime =~ ^[0-9a-f]{64}$ ]]
PGPASSWORD=$(cat /run/secrets/admin)
export PGPASSWORD
# Verification shares loopback. Never join a cluster trusting local users.
[[ $(psql -XAtqw -v ON_ERROR_STOP=1 -c "SELECT bool_and(error IS NULL AND auth_method = 'scram-sha-256') FROM pg_hba_file_rules") == t ]]
{
    printf "\\\\set runtime_password '%s'\n" "$runtime"
    bash /deploy/operations/postgres/migration.sh
} | psql -Xqw -v ON_ERROR_STOP=1
PGPASSWORD=$runtime psql -Xqw -U cg_runtime -c 'SELECT version FROM public.cg_schema_version'
