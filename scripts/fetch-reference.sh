#!/usr/bin/env bash
# Fetch the C++ reference firmware and EV19 hardware (Quicr/hactar) into .reference/hactar
# (git-ignored), or update it. The issue-loop skill reads firmware/ui, firmware/net and
# hardware/datasheets from there. Read it as data; never build or run it.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
dest=.reference/hactar
if [[ -d "$dest/.git" ]]; then
  git -C "$dest" pull -q --ff-only
else
  mkdir -p .reference
  git clone -q --depth 1 https://github.com/Quicr/hactar.git "$dest"
fi
echo "reference: $dest at $(git -C "$dest" log -1 --format='%h %ad' --date=short)"
