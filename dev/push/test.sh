#!/usr/bin/env bash
# Sends notifications the whole way: Zulip server, relay, a stand-in for Google, and back into
# core. Points the server of ../zulip at the relay, which restarts it, and puts it back after.
# Nobody else may use that server meanwhile.
set -euo pipefail
cd "$(dirname "$0")/../.."
base=(docker compose -f dev/zulip/compose.yaml)
certs=dev/zulip/certs
work=$(mktemp -d)
pids=()

finish() {
    status=$?
    trap - EXIT
    if [ $status != 0 ]; then
        cat "$work/relay.log" || true
    fi
    "${base[@]}" -f dev/push/compose.yaml rm -sf relay-tls
    "${base[@]}" up zulip --wait
    kill "${pids[@]}" 2>/dev/null || true
    rm -rf "$work"
    exit $status
}

cargo build -p zooslick-push-relay
cargo nextest run -p zooslick-core --test live_push --no-run

umask 077
mkdir -p "$certs/push"
if [ ! -e "$certs/push/relay.crt" ]; then
    openssl req -newkey rsa:2048 -nodes -subj "/CN=relay.zooslick.test" \
        -keyout "$certs/push/relay.key" -out "$work/relay.csr" 2>/dev/null
    printf '%s\n' "subjectAltName=DNS:relay.zooslick.test" "extendedKeyUsage=serverAuth" \
        "basicConstraints=CA:FALSE" "keyUsage=critical,digitalSignature,keyEncipherment" >"$work/relay.ext"
    openssl x509 -req -in "$work/relay.csr" -CA "$certs/ca.crt" -CAkey "$certs/ca.key" -CAcreateserial \
        -sha256 -days 800 -extfile "$work/relay.ext" -out "$certs/push/relay.crt" 2>/dev/null
fi

secret() {
    "${base[@]}" exec -T zulip sed -n "s/^$1 = //p" /etc/zulip/zulip-secrets.conf
}
org_id=$(secret zulip_org_id) org_key=$(secret zulip_org_key)
keys=$(target/debug/zooslick-push-relay new-key)
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$work/google.key" 2>/dev/null
python3 - "$work" "$org_id" "$org_key" "$(awk '/^secret/ {print $NF}' <<<"$keys")" <<'PY'
import json, sys
work, org_id, org_key, secret = sys.argv[1:]
google = "http://127.0.0.1:18081"
json.dump({
    "project_id": "test", "client_email": "test@example.com", "token_uri": f"{google}/token",
    "private_key": open(f"{work}/google.key").read(),
}, open(f"{work}/google.json", "w"))
json.dump({
    "listen": "127.0.0.1:18080", "database": f"{work}/relay.db", "servers": {org_id: org_key},
    "registration_keys": [secret],
    "fcm": {"service_account_file": f"{work}/google.json", "url": google},
}, open(f"{work}/relay.json", "w"))
PY

python3 dev/push/fake_google.py "$work/delivered" 2>"$work/google.log" & pids+=($!)
target/debug/zooslick-push-relay "$work/relay.json" >"$work/relay.log" 2>&1 & pids+=($!)
trap finish EXIT
"${base[@]}" -f dev/push/compose.yaml up zulip relay-tls --wait

export ZOOSLICK_DEV_CA=$certs/ca.crt ZULIP_LIVE=1 ZOOSLICK_PUSH_DELIVERED=$work/delivered
ZOOSLICK_RELAY_KEY=$(awk '/^public/ {print $NF}' <<<"$keys") \
    cargo nextest run -p zooslick-core --test live_push --run-ignored only --no-capture
cat "$work/relay.log"
