#!/usr/bin/env bash
# Fills the local test server with users, channels and messages. Safe to run again.
set -euo pipefail
cd "$(dirname "$0")"
docker compose exec -T -u zulip zulip bash -c \
    'cat >/tmp/seed.py && cd /home/zulip/deployments/current && ./manage.py shell -c "exec(open(\"/tmp/seed.py\").read(), {\"__name__\": \"seed\"})"' \
    <seed.py
