---
description: Work on a GitHub issue end to end with the spec-first issue loop
argument-hint: <issue-number> [base-branch]
---
Work on Quicr/hactar-rust issue #$1 using the `issue-loop` skill. Follow every step in order and
stop at its gates.

Base branch: $2 (if empty, choose one as step 0 of the skill describes, and say why).

Begin with step 0: read the issue and decide the slice. Report at each gate, and when you finish,
with the commits, validation results and open questions.
