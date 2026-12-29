#!/usr/bin/env bash
# Runs every check. Independent checks run side by side; any failure fails the script.
set -uo pipefail
cd "$(dirname "$0")/.."

logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
names=() pids=()

run() {
    local name=$1
    shift
    "$@" >"$logs/$name" 2>&1 &
    names+=("$name") pids+=($!)
}

run format cargo fmt --all --check
run licenses cargo deny check licenses
# its own build folder, or the two would wait for each other's lock
run clippy env CARGO_TARGET_DIR=target/clippy cargo clippy --workspace --all-targets -- -D warnings
run tests cargo nextest run --workspace --no-tests=pass

failed=0
for i in "${!pids[@]}"; do
    if wait "${pids[$i]}"; then
        echo "ok    ${names[$i]}"
    else
        failed=1
        echo "FAIL  ${names[$i]}"
        cat "$logs/${names[$i]}"
    fi
done
exit $failed
