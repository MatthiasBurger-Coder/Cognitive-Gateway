# ADR-023 — Local admission and credential files (#308)

Proposed for review. ADR-020 and ADR-022 place filesystem authority in the daemon.
An unrelated local user could replace files, redirect an ancestor or block
startup with a FIFO.

* Require a regular file owned by the effective UID, mode 0400 or 0600, for
  admission JSON, PostgreSQL connection strings and connector profiles.
  Digest-bound non-secret definition, source and oracle inputs may be public
  but must also be regular, service-owned and free of group/other writes.
* Walk from the filesystem root with rustix openat, no symlinks or parent
  traversal. Check each opened directory for root or effective UID ownership
  and no group/other writes. Allow a root-owned sticky shared ancestor such
  as /tmp only above a checked directory. Never accept it as the file parent.
  Read only through the validated descriptor. Reopen for each recheck.
* Use the UID visible inside the process namespace, including rootless containers.
  No host UID fallback. Use native Linux storage in WSL. Do not rely on
  synthesized mount permissions. Linux rejects 9P on each opened handle.
  The Linux project-facts tools require procfs to identify mounts. No relaxed
  mount or container profiles.
* Windows requires handle-based owner SID, DACL and reparse-point verification
  throughout the walk. Until supported, refuse protected files and setup on
  Windows and other non-Unix targets. Read-only attributes cannot prove ACLs.

This assumes trustworthy kernel metadata and mount administration. It does
not defend against privileged or same-UID writers or authenticate file contents.
Keep existing schema, digest and size checks. Native Windows support remains
a release limitation.
