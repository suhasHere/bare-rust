#!/usr/bin/env bash
# Prove the tests were written first: at <tests-commit> they must FAIL (to compile or to pass),
# and at HEAD they must PASS.
# Usage: scripts/red-green.sh <tests-commit> [test command...]   (default: make -s test test-19)
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
root=$PWD
commit=${1:?usage: red-green.sh <tests-commit> [test command...]}
shift
if [[ $# -eq 0 ]]; then set -- make -s test test-19; fi

dir=$(mktemp -d "${TMPDIR:-/tmp}/red-green.XXXXXX")
log="$dir.log"
cleanup() { git -C "$root" worktree remove --force "$dir" >/dev/null 2>&1 || true; }
trap cleanup EXIT
git worktree add --detach -q "$dir" "$commit"

echo "red:   '$*' at $(git rev-parse --short "$commit") must FAIL"
if (cd "$dir" && "$@") >"$log" 2>&1; then
  echo "red-green: FAIL - the tests already pass at $commit, so they did not come first" >&2
  exit 1
fi
echo "       failed as expected; last lines (check it is the new tests, not an unrelated break):"
grep -E 'error(\[E[0-9]+\])?:|FAILED|panicked' "$log" | head -8 | sed 's/^/       /'

echo "green: '$*' at HEAD must PASS"
if ! "$@" >"$log" 2>&1; then
  tail -20 "$log" >&2
  echo "red-green: FAIL - the tests do not pass at HEAD" >&2
  exit 1
fi
rm -f "$log"
echo "red-green: ok"
