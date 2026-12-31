#!/usr/bin/env bash
# Makes the dev CA, the server certificate and random passwords in certs/ (gitignored).
# Keeps files that already exist, so it is safe to run again.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
mkdir -p certs/server certs/secrets
host=zulip.localhost # Zulip refuses a hostname without a dot
cert=certs/server/zulip.combined-chain.crt

if [ ! -e certs/ca.crt ]; then
    openssl req -x509 -newkey rsa:2048 -nodes -sha256 -days 3650 \
        -subj "/CN=Zooslick Dev CA" -keyout certs/ca.key -out certs/ca.crt \
        -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign" 2>/dev/null
fi

if [ ! -e "$cert" ] || ! openssl x509 -in "$cert" -noout -checkhost "$host" | grep -q "does match"; then
    openssl req -newkey rsa:2048 -nodes -subj "/CN=$host" \
        -keyout certs/server/zulip.key -out certs/server.csr 2>/dev/null
    # iOS refuses server certificates valid for more than 825 days
    printf '%s\n' "subjectAltName=DNS:$host" "extendedKeyUsage=serverAuth" \
        "basicConstraints=CA:FALSE" "keyUsage=critical,digitalSignature,keyEncipherment" >certs/server.ext
    openssl x509 -req -in certs/server.csr -CA certs/ca.crt -CAkey certs/ca.key -CAcreateserial \
        -sha256 -days 800 -extfile certs/server.ext -out "$cert" 2>/dev/null
fi

for name in postgres_password memcached_password rabbitmq_password redis_password secret_key email_password; do
    [ -e "certs/secrets/$name" ] || printf %s "$(openssl rand -hex 24)" >"certs/secrets/$name"
done
echo "certs ready in $(pwd)/certs"
