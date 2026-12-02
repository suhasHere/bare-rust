#!/usr/bin/env bash
# Convert doc/*.pdf to docs/datasheets/<name>.md with a "=== page N ===" line before each page,
# so agents can grep a fact and cite its page. Needs poppler (pdftotext, pdfinfo).
# Output is git-ignored; run this after cloning or when a PDF changes.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
mkdir -p docs/datasheets

for pdf in doc/*.pdf; do
  name=$(basename "$pdf" .pdf)
  out="docs/datasheets/$name.md"
  if [[ -f "$out" && "$out" -nt "$pdf" ]]; then
    echo "up to date: $out"
    continue
  fi
  pages=$(pdfinfo "$pdf" | awk '/^Pages:/ {print $2}')
  {
    echo "# $name (source: $pdf, $pages pages)"
    echo
    for ((p = 1; p <= pages; p++)); do
      echo "=== page $p ==="
      pdftotext -layout -f "$p" -l "$p" "$pdf" - 2>/dev/null | tr -d '\f' || true
    done
  } > "$out"
  echo "wrote $out ($pages pages)"
done
