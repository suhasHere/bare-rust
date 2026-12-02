#!/usr/bin/env bash
# Repository policy from issue #159, shared by CI and the Claude Code hooks.
# Usage: scripts/policy.sh [files...]   (no args = every tracked .rs file under crates/)
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

[[ $# -eq 0 ]] && set -- $(git ls-files 'crates/**/*.rs')
fail=0

# Print matches that are not on comment lines.
code_hits() { grep -nE "$1" "$2" | grep -vE '^[0-9]+:[[:space:]]*//' || true; }

for f in "$@"; do
  [[ "$f" == *.rs && -f "$f" ]] || continue
  [[ "$f" == */svd_*.rs ]] && continue      # generated
  [[ "$f" == */tests/* ]] && continue       # host-only tests may use std

  hits=$(code_hits '\basync\b|\.await\b' "$f")
  if [[ -n "$hits" ]]; then
    echo "$hits" >&2
    echo "policy: $f uses async (rule 1)" >&2
    fail=1
  fi

  hits=$(code_hits 'extern crate alloc|alloc::|Box::new|Vec::new\(\)|vec!\[' "$f")
  if [[ -n "$hits" ]]; then
    echo "$hits" >&2
    echo "policy: $f uses the heap (rule 3)" >&2
    fail=1
  fi
done

# Rule 2: every package must come from this workspace, unless it is on the allowlist.
external=$(cargo metadata --format-version 1 --offline 2>/dev/null \
  | jq -r '.packages[] | select(.source != null) | .name' \
  | grep -vxF -f scripts/allowed-deps.txt || true)
if [[ -n "$external" ]]; then
  echo "policy: external crates are not allowed (rule 2): $external" >&2
  echo "policy: approved exceptions go in scripts/allowed-deps.txt" >&2
  fail=1
fi

exit $fail
