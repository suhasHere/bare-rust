#!/usr/bin/env bash
# Mutation-test the Rust files changed against <base> with cargo-mutants (a host tool, not a
# crate dependency). A MISSED mutant means no test noticed the change: add a test, or explain in
# the PR why the mutant is equivalent. TIMEOUT counts as caught (a bounded wait looped).
# Only lines changed against <base> are mutated, so older untested code does not show up.
# Exit: 0 all caught, 1 missed mutants, 2 cargo-mutants could not run (never treat as a pass).
# Usage: scripts/mutants.sh <base>
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
base=${1:?usage: mutants.sh <base>}
log=$(mktemp "${TMPDIR:-/tmp}/mutants.XXXXXX")
diff="$log.diff"
git diff "$base"...HEAD >"$diff"
status=0

files=$(git diff --name-only "$base"...HEAD -- 'crates/*/src/*.rs' 'crates/*/src/**/*.rs' |
  grep -v '/svd_' || true)
[[ -z "$files" ]] && { echo "mutants: no changed Rust source"; exit 0; }

for f in $files; do
  [[ -f "$f" ]] || continue
  pkg=$(echo "$f" | cut -d/ -f2)
  case "$pkg" in
    hal) features="hal/stm32f405,hal/std" ;;
    bsp) features="bsp/board-sim,hal/stm32f405,hal/std,bsp/std" ;;
    ui) features="bsp/board-sim,hal/stm32f405,hal/std,bsp/std,ui/std,ui/exit" ;;
    *) echo "mutants: skip $f (no host tests for $pkg)"; continue ;;
  esac
  echo "mutants: $f"
  # args after the first -- go to cargo test, after the second to the test binary.
  # -j 2, not 4: a mutant that makes a test loop allocate runs until the auto timeout
  # (~5x the baseline), and four at once swapped a 16 GB laptop to a halt (#171).
  rc=0
  rm -rf "$log.d"
  cargo mutants -p "$pkg" -f "$f" --test-package "$pkg" --no-default-features \
    --features "$features" --in-diff "$diff" --no-shuffle -j 2 -o "$log.d" \
    -- -- --test-threads=1 >"$log" 2>&1 || rc=$?
  grep -E '^(MISSED|[0-9]+ mutants tested|Found 0 mutants)' "$log" | sed 's/^/  /' || true
  # Decide from the missed list, not the exit code: with both misses and timeouts,
  # cargo-mutants exits 3 (timeouts), which would hide the misses.
  case $rc in
    0 | 2 | 3)
      if grep -q . "$log.d/mutants.out/missed.txt" 2>/dev/null; then
        status=$((status > 1 ? status : 1))
      fi
      ;;
    *)
      tail -5 "$log" | sed 's/^/  /' >&2
      echo "mutants: cargo-mutants failed on $f (exit $rc); this is not a pass" >&2
      status=2
      ;;
  esac
done
rm -rf "$log" "$log.d" "$diff"
exit $status
