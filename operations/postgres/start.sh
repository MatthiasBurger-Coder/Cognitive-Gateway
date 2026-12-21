#!/usr/bin/env bash
set -euo pipefail

# Provision the PostgreSQL credential file if absent, then start the persistent service.
if [[ ${1:-} == --help || ${1:-} == -h ]]; then
  cat <<'HELP'
Usage: operations/postgres/start.sh

Create a private random-password file only if absent; validate and start PostgreSQL.
CG_POSTGRES_ENV_FILE overrides ~/.config/cognitive-gateway/postgres.env (XDG_CONFIG_HOME honored).
Requires Bash, Docker Compose and GNU stat; OpenSSL is required on first start.
Effects: creates credential directories/file, enforces file mode 600, starts the
persistent Compose service, waits for health and migrates the database. Existing credentials/data are retained.
Exit 0: ready/help; 1: dependency/configuration/service failure; 2: usage error.
HELP
  exit 0
fi
if (($#)); then echo 'Unexpected PostgreSQL start arguments; see --help.' >&2; exit 2; fi

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd -P)"
env_file="${CG_POSTGRES_ENV_FILE:-${XDG_CONFIG_HOME:-${HOME:?HOME is required}/.config}/cognitive-gateway/postgres.env}"

if ! command -v docker >/dev/null 2>&1 || ! docker compose version >/dev/null 2>&1; then
  echo 'Docker with the Compose plugin is required.' >&2
  exit 1
fi
if [[ ! -f "$env_file" ]]; then
  if ! command -v openssl >/dev/null 2>&1; then
    echo 'OpenSSL is required to generate the initial database password.' >&2
    exit 1
  fi
  umask 077
  mkdir -p -- "$(dirname -- "$env_file")"
  password="$(openssl rand -hex 32)"
  printf 'CG_POSTGRES_PASSWORD=%s\n' "$password" > "$env_file"
  echo "Created $env_file with a random database password."
fi
chmod 600 "$env_file"
mode="$(stat -c '%a' "$env_file")"
if (( (8#$mode & 077) != 0 )); then
  echo "Database credential file is readable by others: $env_file" >&2
  exit 1
fi
if grep -qx 'CG_POSTGRES_PASSWORD=replace-with-a-long-random-password' "$env_file"; then
  echo "Replace the example database password in $env_file before starting PostgreSQL." >&2
  exit 1
fi

"$repo_root/operations/postgres/compose.sh" config --quiet
"$repo_root/operations/postgres/compose.sh" up -d --wait postgres
runtime_file="${env_file%.env}-runtime.env"
port="$(sed -n 's/^CG_POSTGRES_PORT=//p' "$env_file")"
port="${port:-55432}"
[[ "$port" =~ ^[0-9]+$ ]] || exit 1
if [[ ! -e "$runtime_file" ]]; then
  runtime_password="$(openssl rand -hex 32)"
  (
    umask 077
    set -C
    printf 'CG_POSTGRES_PASSWORD=%s\nCG_POSTGRES_PORT=%s\n' "$runtime_password" "$port" > "$runtime_file"
  )
fi
chmod 600 "$runtime_file"
runtime_password="$(sed -n 's/^CG_POSTGRES_PASSWORD=//p' "$runtime_file")"
[[ "$runtime_password" =~ ^[0-9a-f]{64}$ ]] || exit 1
if ! grep -qx "CG_POSTGRES_PORT=$port" "$runtime_file"; then
  echo "Update CG_POSTGRES_PORT in $runtime_file to match $env_file." >&2
  exit 1
fi

# Keep the password out of command arguments and Compose output.
{
  echo "\\set runtime_password '$runtime_password'"
  bash "$repo_root/operations/postgres/migration.sh"
} | "$repo_root/operations/postgres/compose.sh" exec -T postgres \
  psql -Xq -v ON_ERROR_STOP=1 -U cognitive_gateway -d cognitive_gateway
# Detect a lost or mismatched runtime file without rotating an existing login.
printf '%s\n' "$runtime_password" | "$repo_root/operations/postgres/compose.sh" exec -T postgres sh -ec '
  read -r PGPASSWORD
  export PGPASSWORD
  exec psql -Xqw -h 127.0.0.1 -U cg_runtime -d cognitive_gateway -c "SELECT version FROM public.cg_schema_version"
'
echo "PostgreSQL migrated. Runtime configuration: $runtime_file"
