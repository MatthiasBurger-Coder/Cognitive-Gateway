# Retire an admitted learning scope

`cg-learning-data` manages the development learning projections and
[personal feedback](feedback.md) belonging to the exact canonical scope
and owner of one admitted Linux workspace. Retirement is permanent for
that binding. Other owners, repositories and unrelated memory stay intact.
It requires explicit operator enrollment and a separately held Ed25519
signing key. Use a disposable installation for verification.

## Storage boundary

Before enrolling a scope, dedicate a private native Linux directory outside
all workspaces to the existing session database selector. Keep that selector,
its path and its directory stable and independently durable. Keep directory
permissions at 0700 and file permissions at 0600. Never restore
the directory, its deletion markers or operator keys from data backups.
Replicate the fence ledger independently. If its integrity or availability
is uncertain, quarantine the store and suspend all clients.

Use a single selector and one managed host for the binding. Deploy the
fence-aware capture, review, feedback and broker verifier binaries together.
Disable older binaries and unaudited direct database readers. Pause consumers,
writers and delivery while retiring or restoring a binding. The commands
take an exclusive lock on the selector. Participating readers and writers
use shared locks and refuse a fenced binding even with a pre-deletion
admission. The [publication broker](lesson-publication.md) checks the source
on every use. The [lesson lookup](lesson-reuse.md) also governs preventive
warnings. Discard outstanding client context and cached positive advice.
Keep restores isolated until the ledger, queues and all adapters reconcile.

In the private admission, add `lifecycle` to `sessions.experience_review`.
Set `operator_key` to the 32 public key bytes of a dedicated operator key
distinct from the review key. Set `retention` to an object with exactly
these entries. Each declares `evidence_owner`, `exception`
(reference IDs) and `physical_purge_by` (Unix seconds, null if unknown).
Include applicable holds and expiry dates. An elapsed deadline proves nothing
about removal.

| Adapter | Managed operation and retained exceptions |
| --- | --- |
| source | Export verified source and learning projection. Remove only the scoped projection. |
| lesson | Export signed lesson content and dependency references. Quarantine signed policy inputs. |
| index | Remove corresponding verified execution indexes. |
| feedback | Clear the owner's preference and correction journals, retaining revision metadata. |
| cache, queue, export, publication | Remove confirmed private copies. Withdraw recommendations by denying the live source. |
| audit | Retain immutable development receipts, task and attempt journals, review decisions, warning receipts and deletion evidence under their own policy. |
| backup, external | Quarantine copies. Require separate proof from their owners. |

Each managed file and private export is limited to 64 MiB. The inventory
accepts up to 2,048 records. On a limit error stop the operation and
keep all copies quarantined until the storage owner can reconcile them.

Register managed copies as private files beside the selector, named
`.cg-TARGET-ADAPTER-ID`. Use the target from preview, one of `cache`,
`queue`, `export`, `publication`, `backup`, and a 64-digit hexadecimal ID.
Stage only copies owned by the exact target. Include active turn caches,
publication references and delayed writes when applicable. Retire originals
from service. The manifest includes content hashes for these copies. It
does not reproduce arbitrary file bytes. Unregistered clients, raw files,
delivery recipients, private verification profiles and archived policy inputs
require separate operator handling. Backups are retained. The permanent
fence prevents reactivation through managed APIs.

## Private workflow

From the exact workspace run `cg-learning-data "$ADMISSION" "$REQUEST"`.
Both arguments are absolute private files. Each request contains the
admitted `scope` and an `operation` object.

1. Use `{"action":"preview"}`. Inspect the target, record hashes, counts,
   dependencies and retention exceptions. Confirm
   registration of every store. No credential profile is exported.
2. For export, use `action` of `export` with the returned `manifest` digest.
   The command creates a private `cg.export.v1` file named
   `.cg-TARGET-export-MANIFEST`. Protect it as sensitive data. Preview
   again after export or any inventory change.
3. For retirement, review the complete current `statement`. Sign its compact,
   recursively key-sorted UTF-8 JSON with no trailing newline. Keep that
   statement and signature independently for retries. Supply `action` of
   `fence`, `statement` and the signature byte array `signature`. Only a
   matching signature and unchanged inventory permit a new fence. Acknowledge
   suppression only after the marker and directory have been synced.
4. Use the same signed fields with `action` of `resume` after fencing, a
   lost acknowledgement or an isolated restore. Retry with the identical
   confirmation. Cleanup permits only matching records from the signed
   manifest. On mismatch, halt cleanup and maintain quarantine. Keep the
   redacted receipt. `managed_cleanup` concerns the confirmed projections
   and files only. `physical_purge` stays pending. Obtain independent evidence
   for every adapter, including external deliveries and backup expiry.

## Synthetic verification

The [probe](../../tests/scripts/learning_erasure.py) uses a disposable
PostgreSQL host, generated keys, simulated GitHub responses and the built
operator binaries.

```sh
cargo build --locked -p gateway-daemon --bin cg-local --bin cg-feedback --bin cg-learning-data
CG_TEST_ERASURE=1 python3 -B tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --lib postgres_development_learning_erasure
```
