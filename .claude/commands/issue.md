---
description: Work on a GitHub issue end to end with the spec-first issue loop
argument-hint: <issue-number> [base-branch]
---
Arguments: `$ARGUMENTS`. The first word is the Quicr/hactar-rust issue number. The optional second
word is the base branch. If there is no base, choose one as step 0 of the skill describes, and say why.

Work on that issue using the `issue-loop` skill. Follow every step in order and stop at its gates.
Begin with step 0: read the issue and decide the slice. Report at each gate, and when you finish,
with the commits, validation results and open questions.

Run commands one at a time rather than chained with pipes or loops, so each one can be checked
against the permission list.
