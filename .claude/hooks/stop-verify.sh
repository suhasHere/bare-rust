#!/usr/bin/env bash
# Stop hook: if anything under crates/ changed, the agent may not finish until
# the host tests and both ARM builds pass. Exit 2 keeps the agent working.
input=$(cat)
[[ $(jq -r '.stop_hook_active // false' <<<"$input") == "true" ]] && exit 0   # no loops
cd "$(git rev-parse --show-toplevel)" || exit 0

changed=$(git status --porcelain -- crates)
[[ -z "$changed" ]] && exit 0

if ! out=$(make -s test build build-mgmt 2>&1); then
  { echo "Not done yet: these checks fail."; echo "$out" | grep -vE '^ +Running ' | tail -60; } >&2
  exit 2
fi
exit 0
