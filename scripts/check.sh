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
# clippy and tests share the cargo build lock, so they run one after the other
run clippy-and-tests bash -c '
    cargo clippy --workspace --all-targets -- -D warnings; a=$?
    cargo nextest run --workspace --no-tests=pass; b=$?
    exit $((a | b))'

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
