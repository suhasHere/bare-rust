#!/usr/bin/env bash
# One git worktree per issue, so several agent sessions can work in parallel.
#   scripts/wt.sh new <issue> <slug>   worktree + branch agent/<issue>-<slug> from $BASE (default origin/main), then start claude
#   scripts/wt.sh ls                   list worktrees
#   scripts/wt.sh rm <issue>           remove the worktree for <issue> and its merged branch
# Set NO_CLAUDE=1 to create the worktree without starting a session.
set -euo pipefail
root=$(git rev-parse --show-toplevel)
base="$root/../$(basename "$root")-wt"

case "${1:-}" in
  new)
    [[ $# -eq 3 ]] || { echo "usage: wt.sh new <issue> <slug>" >&2; exit 1; }
    issue=$2; slug=$3
    dir="$base/$issue-$slug"; branch="agent/$issue-$slug"
    git fetch -q origin
    git worktree add "$dir" -b "$branch" "${BASE:-origin/main}"
    echo "worktree: $dir  branch: $branch"
    [[ "${NO_CLAUDE:-}" == 1 ]] && exit 0
    cd "$dir"
    exec claude "Work on issue #$issue. Start with: gh issue view $issue. Follow CLAUDE.md. Post a plan before writing code."
    ;;
  ls)
    git worktree list
    ;;
  rm)
    [[ $# -eq 2 ]] || { echo "usage: wt.sh rm <issue>" >&2; exit 1; }
    dir=$(git worktree list --porcelain | awk '/^worktree / {print $2}' | grep "/$2-" | head -1 || true)
    [[ -n "$dir" ]] || { echo "no worktree for issue $2" >&2; exit 1; }
    branch="agent/$(basename "$dir")"
    git worktree remove "$dir"
    git branch -d "$branch"
    ;;
  *)
    echo "usage: wt.sh new <issue> <slug> | ls | rm <issue>" >&2
    exit 1
    ;;
esac
