#!/usr/bin/env bash
# cargo test runs test binaries one after another; this runs them all at once.
set -euo pipefail

cd "$(dirname "$0")/.."

selection=("$@")
if [ ${#selection[@]} -eq 0 ]; then
    selection=(--workspace)
fi

binaries=$(
    cargo test "${selection[@]}" --lib --bins --tests --no-run --message-format=json-render-diagnostics |
        jq -r 'select(.profile.test == true and .executable != null) | .executable'
)

logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT

pids=()
names=()
for binary in $binaries; do
    name=$(basename "$binary")
    "$binary" -q >"$logs/$name" 2>&1 &
    pids+=("$!")
    names+=("$name")
done

failed=0
total=0
for index in "${!pids[@]}"; do
    name=${names[$index]}
    if ! wait "${pids[$index]}"; then
        failed=$((failed + 1))
        echo "==== FAILED: $name"
        cat "$logs/$name"
    fi
    passed=$(sed -n 's/^test result: [a-zA-Z]*\. \([0-9]*\) passed.*/\1/p' "$logs/$name")
    total=$((total + ${passed:-0}))
done

echo "${#pids[@]} test binaries, $total tests passed, $failed binaries failed"
[ "$failed" -eq 0 ]
