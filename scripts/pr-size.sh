#!/usr/bin/env bash
# Changed lines against <base>, not counting generated files and PDFs. Exit 1 if over <limit>.
# Usage: scripts/pr-size.sh <base> [limit]   (default limit 400, CLAUDE.md "Git and PRs")
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
base=${1:?usage: pr-size.sh <base> [limit]}
limit=${2:-400}

total=0
tests=0
while read -r added deleted path; do
  [[ "$added" == "-" ]] && continue # binary
  case "$path" in
    crates/hal/src/svd_*.rs | docs/board/*-ioc.md | doc/*) continue ;; # generated or vendor
  esac
  n=$((added + deleted))
  total=$((total + n))
  case "$path" in */tests/*) tests=$((tests + n)) ;; esac
done < <(git diff --numstat "$base"...HEAD)

echo "pr-size: $total changed lines ($tests in tests), limit $limit"
if [[ $total -gt $limit ]]; then
  echo "pr-size: over the limit; split at a natural seam or explain in the PR why not" >&2
  exit 1
fi
