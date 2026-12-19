# Source and adaptation

Adapted on 2026-10-10 from the existing user-named skill at:
`/mnt/d/Projects/Tiny-Swarm-World/.agents/skills/three-amigos-requirement-gatekeeper/`.
Original SKILL.md SHA-256: `76659e618cb706e8990cdf44441aeaed219465044175826adca5357ae8acc5b4`.

The original checkout is unchanged. This repository-owned version replaces
TSW-specific Python/QUALITY.md/workflow assumptions with target-repository
inspection and includes delivery-path, prerequisite, evidence-level and
closure checks derived from EPIC-04. The
[historical validation](../../../../docs/three-amigos-skill-validation.md)
links to the archived EPIC-04 gap plan.

The [current workflow](../SKILL.md) uses three dedicated subagents for
business, architecture and QA to refine requirements together. They verify
claims against primary sources, cross-check one another's findings, and
reconcile executed evidence against the delivered candidate before closure.
When delegation is unavailable, the workflow discloses the single-agent
role passes.
