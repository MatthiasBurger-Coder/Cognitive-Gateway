# Recovery after an uncertain admission

[Issue #597](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/597)
characterization against `ebb81bfcf88bf03e4f7d9c1f4a0bab8847cb52a0`.
Use the following commands at the revision containing these fixtures, from
the repository root on Linux with Docker and the locked dependencies cached.

```sh
cargo test --locked --offline -p gateway-daemon --test governed_memory
python3 -B -m unittest discover -s tests/contracts -p test_memory_replay.py
CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18 python3 tests/scripts/cognitive-test-host.py -- bash -ec '
{ bash operations/postgres/migration.sh; cat tests/contracts/memory_replay.sql; } | docker exec -i "$CG_COGNITIVE_TEST_CONTAINER" psql -Xq -v ON_ERROR_STOP=1 -U cognitive_gateway -d cognitive_gateway
cargo test --locked --offline -p gateway-daemon --test postgres_experience -- --include-ignored'
```

## What the probes establish

The [admission test](../crates/gateway-daemon/tests/governed_memory.rs)
injects the same storage error before and after the inner commit. A fresh
client reads the retained store by scope and ID. Only the missing write
needs a retry. Each path ends with one pending record and one decision.
An identical replay and a changed digest both return Duplicate.
[Operator recovery](../crates/gateway-daemon/src/local_sessions/experience.rs)
checks the record under `experience-{run}` after a duplicate, normalizing
creation time. Treat an unavailable read as unresolved. These client
reconstructions do not simulate process death or a network interruption.

The [database tests](../crates/gateway-daemon/tests/postgres_experience.rs)
cover concurrent matching writers, both sequential orders and a changed
digest on retry. The [layout probe](../tests/contracts/memory_replay.sql)
ran after a second application of the current migrations on disposable
PostgreSQL 18. The scope scan returned 1,000 rows. The active source
lookup used `cg_memory_current_snapshot` and returned one. Plans can vary.
The partial index permits an alias after forgetting. Rolling back a trial
column addition and alias insert retained the forgotten row, cleared
payload and decision. The outer transaction discards the synthetic rows.

## Remaining limits

The [accounting fixture](../tests/contracts/test_memory_replay.py) rebuilds
one three-unit budget from its journal. Two units spent and one outstanding
leave zero available. Reject missing usage and repeated settlement.
Count each currently eligible session once within one fixed scope and
fingerprint window. Production accounting, concurrent conflicting digests,
independent withdrawal checks, old and new reader compatibility and rollback
with durable reservations still need the [R4 and I2 work](epic-14-session-reflection.md).
