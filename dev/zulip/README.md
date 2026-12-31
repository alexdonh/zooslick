# Local Zulip server

For testing only. Listens on `https://zulip.localhost:8443`, reachable from this machine only.

```sh
./setup.sh                                  # dev CA, certificate, random passwords
docker compose run --rm zulip app:init      # first time only
docker compose up zulip --wait
./seed.sh                                   # test data, safe to run again
curl --cacert certs/ca.crt https://zulip.localhost:8443/api/v1/server_settings
```

To test the oldest supported version, use a separate project so the databases do not mix:

```sh
export ZULIP_TAG=12.1-0 COMPOSE_PROJECT_NAME=zooslick-zulip-12
```

Both versions use port 8443, so run one at a time.

## Trusting the dev CA (debug builds only)

- Mac: `export ZOOSLICK_DEV_CA=$PWD/certs/ca.crt`
- iOS simulator: `xcrun simctl keychain booted add-root-cert certs/ca.crt`
- Android emulator: `adb reverse tcp:8443 tcp:8443`; the debug build gives its dev server client this CA and maps `zulip.localhost` to 127.0.0.1

## Test users

`alice` (owner), `bob` (member), `carol` (moderator), `dave` (guest) and `erin` (member), all `@zooslick.test` with password `zooslick-dev-password`. Only for `erin` does the server keep drafts, as tests share the others.

Reset everything, deleting all test data: `docker compose down -v`.
