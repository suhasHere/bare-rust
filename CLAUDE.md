# hactar-rust

Bare-metal Rust firmware for the Hactar device. No OS, no allocator, no async.

- UI MCU: STM32F405RG, Cortex-M4F, target thumbv7em-none-eabihf, crate `ui`
- MGMT MCU: STM32F072CB, Cortex-M0, target thumbv6m-none-eabi, crate `mgmt`
- Layering: `ui` tasks -> `bsp` board drivers -> `hal` registers. A layer only calls the one below.
- Tasks are run-to-completion, scheduled with a time and memory budget (`TaskInfo` in
  crates/ui/src/tasks/mod.rs), and talk through `Channel` messages (`Msg` in crates/ui/src/msg.rs).
  Read Architecture.md before touching tasks, channels or messages.

## Working on an issue
- Use `/issue <n> [base]` (skill `issue-loop`): sources, Draft spec, failing tests, code,
  red-green, mutation check, size check, independent review, fixes. It stops at human gates.
- C++ reference firmware: `scripts/fetch-reference.sh` puts Quicr/hactar in `.reference/hactar`.
  It is the reference for behaviour and configuration; datasheets win when they disagree.

## Build and test
- `make run-sim`      run the UI on the host simulator board (board-sim)
- `make test`         all host tests, single-threaded
- `make build`        UI firmware for hactar12; `make build-19` for EV19 (board-hactar19);
  `make build-mgmt` for the MGMT chip
- `make test-19`      EV19 board conformance against docs/board/hactar19-ioc.md
- `scripts/check-all.sh`  everything CI runs; run it before you say you are done
- Do NOT flash hardware (`make flash*`, `cargo flash`, `probe-rs`) unless asked. The bench is shared.

## Hard rules (issue #159). CI enforces the ones a script can check.
1. No `async`, `.await` or executors. All code is non-blocking, run-to-completion.
2. No new crates.io dependencies. If you think one is needed, stop and say why.
   Approved exceptions live in scripts/allowed-deps.txt (human-owned).
3. No heap. Fixed-size buffers. Large buffers go in `TaskData`, not on the stack.
4. Simple code a reviewer can check line by line: short functions, no clever generics or new macros.
5. Every register access gets a source comment naming the document and section,
   e.g. `// RM0090 §7.3.2 RCC_PLLCFGR` (F405/407 RCC is chapter 7; chapter 6 is F42x/43x).
6. Never edit generated files: `crates/hal/src/svd_*.rs` (output of svd2rusty).
7. Every change ships with tests. Bug fix: write the failing test first.
8. Prefer APIs shaped like well-known open-source ones (embedded-hal naming) even though
   we reimplement them.

## Hardware facts
- Datasheets and reference manuals are PDFs in doc/.
- Run `scripts/datasheets-to-text.sh` to create searchable text with `=== page N ===`
  markers in docs/datasheets/, then use the `datasheet-lookup` skill.
- Never state a register value, bit position, width or timing from memory. Cite the page.
- EV19 pins and peripheral settings: docs/board/hactar19.md and the generated hactar19-ioc.md.
  Regenerate the latter with scripts/ioc-to-md.py; never edit it by hand.

## Specs
- specs/<area>/spec.md is the source of truth for cross-chip protocols and task contracts.
  Rules are in specs/README.md.
- Requirements are numbered `REQ-<AREA>-NNN`. Put the ID in a comment in the test that covers it.
- If the code and an Approved spec disagree, stop and ask. Do not edit the spec to match the code.

## Git and PRs
- Branch: `agent/<issue>-<slug>` for agents, `<user>/<slug>` for humans.
- Commit subject: one line, imperative, says what and why
  (e.g. "Fix off-by-one in MicroSeconds::sub across a timer wrap").
- Keep PRs under ~400 changed lines, not counting generated files. Split otherwise.
- Fill in .github/pull_request_template.md: issue, datasheet pages consulted, how it was tested.
- Shell: chain dependent steps with `&&`, never `;`. The shell is zsh, so `$FLAGS` does not split into words.
  Never treat empty output as a pass.
