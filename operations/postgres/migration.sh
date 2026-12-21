#!/usr/bin/env bash
# Emit one psql transaction. The caller supplies the authenticated psql process.
set -euo pipefail
if [[ ${1:-} == --help || ${1:-} == -h ]]; then
  echo "Usage: bash operations/postgres/migration.sh | psql -X -v ON_ERROR_STOP=1"
  exit 0
fi
if (($#)); then exit 2; fi
cd "$(dirname -- "${BASH_SOURCE[0]}")/../../crates/gateway-daemon/migrations"
files=(001_verified_executions.sql 002_governed_memory.sql 003_sessions.sql)
cat begin.sql
for i in "${!files[@]}"; do
  echo "\if :v$((i+1))"
  cat "${files[i]}"
  echo '\endif'
done
echo 'SAVEPOINT verify_layout; CREATE SCHEMA cg_expected; SET LOCAL search_path = cg_expected;'
cat "${files[@]}"
echo 'SET LOCAL search_path = public, pg_temp;'
cat finish.sql
