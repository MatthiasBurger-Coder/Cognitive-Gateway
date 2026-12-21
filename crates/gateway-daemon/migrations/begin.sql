\set ON_ERROR_STOP on
BEGIN;
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '30s';
SET LOCAL synchronous_commit = on;
SET LOCAL search_path = public, pg_temp;
SELECT pg_advisory_xact_lock(313, 7);

-- Only the dedicated Compose/test database opts into cluster role bootstrap.
\if :{?runtime_password}
SELECT current_database() AS gateway_db \gset
REVOKE TEMPORARY ON DATABASE :"gateway_db" FROM PUBLIC;
SELECT NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'cg_runtime') AS provision \gset
\if :provision
CREATE ROLE cg_runtime LOGIN PASSWORD :'runtime_password';
\endif
\endif

CREATE TABLE IF NOT EXISTS cg_schema_version (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    version integer NOT NULL
);
DO $$
BEGIN
    IF EXISTS (SELECT FROM cg_schema_version WHERE version NOT BETWEEN 1 AND 3) THEN
        RAISE EXCEPTION 'unsupported gateway schema';
    END IF;
END $$;
SELECT coalesce(max(version), 0) < 1 AS v1,
       coalesce(max(version), 0) < 2 AS v2,
       coalesce(max(version), 0) < 3 AS v3 FROM cg_schema_version \gset
