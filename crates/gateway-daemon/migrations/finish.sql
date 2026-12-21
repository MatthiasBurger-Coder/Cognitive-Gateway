-- An unversioned installation may contain only a subset of the stores.
-- Compare the resulting layout against the same migrations in a scratch schema.
DO $$
DECLARE
    expected record;
    actual regclass;
BEGIN
    FOR expected IN SELECT oid, relname FROM pg_class
        WHERE relnamespace = 'cg_expected'::regnamespace AND relkind = 'r'
    LOOP
        actual := format('public.%I', expected.relname)::regclass;
        IF (SELECT count(DISTINCT layout) FROM (
            SELECT attrelid, array_agg(ROW(attname, atttypid, atttypmod, attnotnull)
                                      ORDER BY attnum) AS layout
            FROM pg_attribute WHERE attrelid IN (actual, expected.oid)
                AND attnum > 0 AND NOT attisdropped GROUP BY attrelid
        ) cols) <> 1 OR EXISTS (
            SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conrelid = expected.oid
            EXCEPT SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conrelid = actual
        ) OR EXISTS (
            SELECT split_part(pg_get_indexdef(indexrelid), ' USING ', 2)
                FROM pg_index WHERE indrelid = expected.oid AND indisunique
            EXCEPT SELECT split_part(pg_get_indexdef(indexrelid), ' USING ', 2)
                FROM pg_index WHERE indrelid = actual AND indisunique AND indisvalid
        ) THEN
            RAISE EXCEPTION 'incompatible gateway table %', expected.relname;
        END IF;
    END LOOP;
END $$;
ROLLBACK TO SAVEPOINT verify_layout;

DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'cg_runtime'
        AND rolcanlogin AND NOT (rolsuper OR rolcreaterole OR rolcreatedb OR rolreplication OR rolbypassrls))
        OR EXISTS (SELECT FROM pg_auth_members WHERE member = 'cg_runtime'::regrole)
        OR has_schema_privilege('cg_runtime', 'public', 'CREATE')
        OR has_database_privilege('cg_runtime', current_database(), 'CREATE,TEMPORARY')
        OR EXISTS (SELECT FROM pg_class WHERE relowner = 'cg_runtime'::regrole
                   AND relnamespace = 'public'::regnamespace)
        OR has_table_privilege('cg_runtime', 'cg_schema_version', 'INSERT,UPDATE,DELETE,TRUNCATE')
    THEN
        RAISE EXCEPTION 'invalid runtime privileges';
    END IF;
END $$;
GRANT USAGE ON SCHEMA public TO cg_runtime;
GRANT SELECT ON cg_schema_version TO cg_runtime;
GRANT SELECT, INSERT ON cg_consent_keys TO cg_runtime;
GRANT SELECT, INSERT, UPDATE ON cg_cognitive_journals TO cg_runtime;
GRANT SELECT, INSERT, UPDATE, DELETE ON cg_verified_executions,
    cg_memory_entries, cg_memory_decisions TO cg_runtime;
INSERT INTO cg_schema_version(version) VALUES (3)
ON CONFLICT (singleton) DO UPDATE SET version = 3 WHERE cg_schema_version.version < 3;
COMMIT;
