# Specs

Specs are the source of truth for behaviour that crosses a boundary: chip-to-chip protocols
(UI-MGMT #163, UI-NET #162), task contracts (#169), and anything a test must pin down.

## Rules
- One directory per area: `specs/<area>/spec.md`, started from `_template/spec.md`.
- Every requirement has an ID, `REQ-<AREA>-NNN`, and uses MUST / SHOULD. IDs are never reused or renumbered.
- A spec is `Status: Draft` until a CODEOWNER approves it in a PR, then `Status: Approved`.
- Every requirement in an Approved spec is covered by at least one test that names its ID in a
  comment, e.g. `// REQ-UINET-003`. `scripts/check-trace.sh` checks this in CI.
- A spec change goes in its own PR, before the code that implements it.
- Agents may draft specs and list open questions. A human decides the open questions.
