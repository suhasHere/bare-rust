#!/usr/bin/env bash
# Run the checks CI runs, in order, stopping at the first failure.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

step() { echo; echo "== $*"; }

step "rustfmt"
cargo fmt --all --check

step "policy (#159)"
scripts/policy.sh

step "spec traceability"
scripts/check-trace.sh

step "simulator run"
make -s run-sim

step "host tests"
make -s test
make -s test-19

step "ARM builds"
make -s build
make -s build-19
make -s build-mgmt

echo; echo "All checks passed."
