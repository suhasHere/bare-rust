---
name: issue-loop
description: Take a GitHub issue from sources to a reviewed, PR-ready branch using the hactar spec-first loop (sources, Draft spec, failing tests, code, red-green, mutation check, size check, independent review, fixes). Use for any feature, driver or bug issue. Do not use for docs-only or tooling-only changes.
---

# Issue loop

Each step lists what it must produce. Do not skip a step. Stop at a **GATE** and report instead
of guessing. Work in the issue's own worktree (`BASE=<base> scripts/wt.sh new <n> <slug>`).

## 0. Understand and slice
- `gh issue view <n> -R Quicr/hactar-rust`, read CLAUDE.md, Architecture.md and the code it touches.
- Pick the base: the branch that holds what the issue needs. EV19 work goes on
  `agent/161-hactar19-board`, and I2C devices on `agent/173-i2c-hal`. Otherwise use `ai-first`.
- If the issue is bigger than about 400 changed lines, choose the first useful slice and list the
  rest as follow-ups. Output: one paragraph saying what this slice delivers and what it does not.

## 1. Sources of truth (no code yet)
In order of authority:
1. **Datasheets and reference manuals** in doc/, as page-anchored text in docs/datasheets
   (`scripts/datasheets-to-text.sh`, skill `datasheet-lookup`). If a datasheet is missing, add the
   vendor PDF to doc/ and its revision to docs/datasheets/INDEX.md in its own commit.
2. **The EV19 configuration**, docs/board/hactar19-ioc.md, generated from the C++ CubeMX project.
3. **The C++ firmware in Quicr/hactar** (firmware/ui, firmware/net). It is known to run on
   EV19, so it is the reference for behaviour and configuration: register values, init order,
   bus speeds, layouts and sequences. Cite it as file:line. It is not the truth: where it
   disagrees with a datasheet, the datasheet wins, and the spec records the difference.
   Known examples: the EEPROM write limited to one page, and the keyboard Spk_Col.

Every fact you will use gets a citation: document, section, page, or file:line.

## 2. Spec (Draft)
- Write `specs/<area>/spec.md` from specs/_template. Use numbered MUST/SHOULD requirements,
  `REQ-<AREA>-NNN`, and keep the status Draft.
- Put every undecided point under Open questions, as options with one marked "(recommended)".
- **GATE A:** if a decision changes hardware behaviour, safety (for example drive strength or
  shorts), scope or a cross-chip interface, mark it **Blocking**, commit the spec, and stop. Do
  not write code that depends on it.
- Commit: `Draft spec for ... (#<n>)`.

## 3. Failing tests
- Write tests that cite their REQ in a comment. Hardware is replaced by a fake or a model that
  follows the datasheet (see crates/bsp/tests/eeprom_tests.rs and keyboard_tests.rs).
- On the host, registers are a map: call `hal::init` first, and read values back to check them.
- Every loop in a test or helper has a fixed iteration limit and panics when it hits it. A mutant
  that never ends the loop must fail fast, not push into a `Vec` until the host swaps (#171).
- Commit the tests alone and note the commit hash. They must fail (compile or run).

## 4. Implementation
- Write the smallest code that meets the spec, with a datasheet citation on every register access.
- `scripts/check-all.sh` must pass. Commit.

## 5. Prove it
- `scripts/red-green.sh <tests-commit> <targeted cargo test command>` must print `red-green: ok`.
- `scripts/mutants.sh <base>`: for each MISSED mutant, add a test, or write down why it is equivalent.
  Exit 2 means the tool did not run. That is not a pass.
- `scripts/pr-size.sh <base>`: if over the limit, split at a natural seam into stacked branches,
  rebuild them from the final tree, and confirm `git diff <final-tree> HEAD` is empty.

## 6. Independent review
- Start the `independent-reviewer` subagent with only the worktree, the base branch and the
  spec path. Do not tell it what you think is right.

## 7. Fix findings
- For each finding: change the spec if it is a requirement gap, add a failing test, then fix it,
  as new commits. Never rewrite pushed history.
- Findings that need a human decision go into the spec's Open questions as Blocking (GATE A).
- Repeat steps 5 and 6 if the fixes were substantial.

## 8. Hand-off
- **GATE B:** pushing and opening a PR need approval. Never merge.
- PR body (.github/pull_request_template.md) also lists: Requirements covered, Sources (with
  pages), Validation (red-green, mutants with justified misses, check-all, what is untested and
  needs a board), Decisions (Agent vs Maintainer), Open questions.
- Final report: the slice delivered, the commits, validation results, gates hit, and open questions.

## Shell rules (each one comes from a real mistake)
- Chain dependent steps with `&&`, never `;`. A `;` before `git commit` commits a broken build.
- The shell is zsh: `$FLAGS` is not split into words. Write flags out, or use an array.
- Never trust empty output. If a check prints nothing, find out why before calling it a pass.
- `git cherry-pick` has no `-q`. After any restack, diff the tree against the original.
