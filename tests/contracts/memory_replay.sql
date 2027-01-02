-- #597. Only on the disposable host, after the project migrations.
-- These are layout probes, not serialized ExperienceRecords.
\set ON_ERROR_STOP on
BEGIN;
INSERT INTO cg_memory_entries
    (scope, id, revision, eligibility_version, state, source_snapshot, record_json, payload_forgotten)
SELECT 'probe-597', 'key-' || i, 1, 1, 'PENDING', 'source-' || i, '{}', false
FROM generate_series(1, 1000) AS i;
ANALYZE cg_memory_entries;
EXPLAIN (ANALYZE, COSTS OFF, TIMING OFF, SUMMARY OFF)
SELECT * FROM cg_memory_entries WHERE scope = 'probe-597' ORDER BY id;
EXPLAIN (ANALYZE, COSTS OFF, TIMING OFF, SUMMARY OFF)
SELECT * FROM cg_memory_entries
WHERE scope = 'probe-597' AND source_snapshot = 'source-1' AND state <> 'FORGOTTEN';

UPDATE cg_memory_entries SET state = 'FORGOTTEN', record_json = '{"payload":null}',
    payload_forgotten = true, revision = 2, eligibility_version = 2
WHERE scope = 'probe-597' AND id = 'key-1';
INSERT INTO cg_memory_decisions VALUES ('probe-597', 'key-1', 2, '{"action":"Forget"}');

SAVEPOINT before_alter;
ALTER TABLE cg_memory_entries ADD COLUMN probe_only boolean;
-- Current partial index permits this alias. Preserve the baseline separately
-- from the desired withdrawal policy.
INSERT INTO cg_memory_entries
    (scope, id, revision, eligibility_version, state, source_snapshot, record_json, payload_forgotten)
VALUES ('probe-597', 'alias', 1, 1, 'PENDING', 'source-1', '{}', false);
ROLLBACK TO SAVEPOINT before_alter;

DO $$
BEGIN
    IF EXISTS (SELECT FROM information_schema.columns WHERE table_schema = 'public'
            AND table_name = 'cg_memory_entries' AND column_name = 'probe_only')
       OR (SELECT count(*) FROM cg_memory_entries WHERE scope = 'probe-597') <> 1000
       OR EXISTS (SELECT FROM cg_memory_entries WHERE scope = 'probe-597' AND id = 'alias')
       OR NOT EXISTS (
           SELECT FROM cg_memory_entries e JOIN cg_memory_decisions d
               ON (e.scope, e.id, e.revision) = (d.scope, d.id, d.output_revision)
           WHERE e.scope = 'probe-597' AND e.id = 'key-1' AND e.payload_forgotten
             AND e.state = 'FORGOTTEN' AND e.record_json = '{"payload":null}'
             AND d.decision_json = '{"action":"Forget"}'
       ) THEN
        RAISE EXCEPTION 'rollback changed withdrawal history or layout';
    END IF;
END $$;
ROLLBACK;
