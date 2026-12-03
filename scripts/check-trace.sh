#!/usr/bin/env bash
# Requirement traceability (specs/README.md):
#  - every REQ in an Approved spec appears in at least one .rs file under crates/
#  - every REQ cited in crates/ exists in some spec
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
fail=0
pattern='REQ-[A-Z][A-Z0-9]*-[0-9]{3}'

specs=$(ls specs/*/spec.md 2>/dev/null | grep -v '/_template/' || true)
[[ -z "$specs" ]] && { echo "check-trace: no specs yet"; exit 0; }

for spec in $specs; do
  grep -q '^Status: Approved' "$spec" || continue
  for req in $(grep -oE "$pattern" "$spec" | sort -u || true); do
    if ! grep -rqw --include='*.rs' "$req" crates; then
      echo "untested: $req ($spec)"
      fail=1
    fi
  done
done

known=$(cat $specs | grep -oE "$pattern" | sort -u || true)
for req in $(grep -rhoE --include='*.rs' "$pattern" crates | sort -u || true); do
  if ! grep -qx "$req" <<<"$known"; then
    echo "unknown requirement cited in code: $req"
    fail=1
  fi
done

[[ $fail -eq 0 ]] && echo "check-trace: ok"
exit $fail
