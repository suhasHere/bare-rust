#!/usr/bin/env bash
# PostToolUse hook for Edit/Write on Rust files: format, run policy, type-check the sim build.
# Exit 2 sends stderr back to the agent so it fixes the problem.
input=$(cat)
file=$(jq -r '.tool_input.file_path // empty' <<<"$input")
[[ "$file" == *.rs && -f "$file" ]] || exit 0
cd "$(git rev-parse --show-toplevel)" || exit 0

rustfmt --edition 2021 "$file" 2>/dev/null
scripts/policy.sh "$file" || exit 2

if [[ "$file" == */crates/mgmt/* ]]; then
  check=(cargo check -q -p mgmt --no-default-features --features hal/stm32f072 --target thumbv6m-none-eabi)
else
  check=(cargo check -q -p ui -p bsp -p hal --no-default-features
         --features bsp/board-sim,hal/stm32f405,hal/std,bsp/std,ui/std,ui/exit)
fi
if ! out=$("${check[@]}" 2>&1); then
  echo "$out" | tail -40 >&2
  exit 2
fi
exit 0
