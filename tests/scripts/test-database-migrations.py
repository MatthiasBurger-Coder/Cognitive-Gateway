"""HARD-07 regression checks against an isolated PostgreSQL cluster."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import runpy
import subprocess

ROOT = Path(__file__).resolve().parents[2]
Host = runpy.run_path(str(Path(__file__).with_name('cognitive-test-host.py')))['CognitiveTestHost']
migration = subprocess.check_output(['bash', ROOT / 'operations/postgres/migration.sh'], text=True)


def check(host):
    def sql(statement, user='cognitive_gateway', failure=None):
        result = subprocess.run(['docker', 'exec', '-i', host.name, 'psql', '-XqAt',
                                 '-v', 'ON_ERROR_STOP=1', '-U', user, '-d', 'cognitive_gateway'],
                                input=statement, text=True, capture_output=True, timeout=40)
        if failure:
            assert result.returncode == 3 and failure in result.stderr, result.stderr
        else:
            assert result.returncode == 0, result.stderr
        return result.stdout.strip()

    for statement in ('CREATE TABLE forbidden(i int)', 'CREATE TEMP TABLE forbidden(i int)', 'ALTER TABLE cg_memory_entries ADD x int',
                      'UPDATE cg_schema_version SET version=4'):
        sql(statement, 'cg_runtime', 'must be owner' if statement.startswith('ALTER') else 'permission denied')
    # Wait for proof the lock is held before starting the bounded contender.
    with subprocess.Popen(['docker', 'exec', '-i', host.name, 'psql', '-XqAt',
                           '-U', 'cognitive_gateway', '-d', 'cognitive_gateway'],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as holder:
        holder.stdin.write("BEGIN; SELECT pg_advisory_xact_lock(313, 7); SELECT 'held';\n")
        holder.stdin.flush()
        assert holder.stdout.readline() == '\n'
        assert holder.stdout.readline().strip() == 'held'
        sql(migration, failure='lock timeout')
        holder.communicate('ROLLBACK;\n', timeout=10)
    sql('GRANT CREATE ON SCHEMA public TO cg_runtime')
    sql(migration, failure='invalid runtime privileges')
    sql('REVOKE CREATE ON SCHEMA public FROM cg_runtime')
    sql('UPDATE cg_schema_version SET version=4')
    sql(migration, failure='unsupported gateway schema')
    assert sql('SELECT version FROM cg_schema_version') == '4'

    sql("""UPDATE cg_schema_version SET version=1;
           DROP TABLE cg_memory_entries, cg_memory_decisions, cg_cognitive_journals, cg_consent_keys;
           INSERT INTO cg_verified_executions VALUES ('legacy','m','trace',1,'{}','{}');""")
    sql(migration)
    assert sql("SELECT memory_id FROM cg_verified_executions", 'cg_runtime') == 'm'
    assert sql("SELECT version FROM cg_schema_version") == '3'

    # Simulate a pre-versioned database with a journal and a broken consent table.
    sql("""DROP TABLE cg_schema_version, cg_verified_executions, cg_memory_entries, cg_memory_decisions;
           INSERT INTO cg_cognitive_journals VALUES ('legacy','test',1,'body','digest');
           ALTER TABLE cg_consent_keys DROP COLUMN secret;""")
    sql(migration, failure='incompatible gateway table')
    assert sql("SELECT to_regclass('cg_schema_version') IS NULL AND to_regclass('cg_memory_entries') IS NULL") == 't'
    sql('DROP TABLE cg_consent_keys')
    with ThreadPoolExecutor(max_workers=3) as pool:
        list(pool.map(sql, [migration] * 3))
    assert sql('SELECT version FROM cg_schema_version', 'cg_runtime') == '3'
    assert sql('SELECT payload FROM cg_cognitive_journals', 'cg_runtime') == 'body'
    sql(migration)
    assert sql('SELECT count(*) FROM cg_schema_version') == '1'


if __name__ == '__main__':
    with Host() as host:
        check(host)
