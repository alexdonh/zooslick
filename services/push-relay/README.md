# Push relay

Delivers notifications of your Zulip servers to phones with Zooslick.

Apple and Google accept notifications for an app only from whoever publishes the app. So Zulip servers send theirs to this relay, which holds the credentials of the app and passes them on. It takes the place of Zulip's own push service, which knows only Zulip's own apps.

Messages are encrypted between the Zulip server and the phone. The relay sees which server sends to which device and when, but no names and no text.

## What you need

- A machine with Docker, and a public host name for it, here `relay.example.com`
- A certificate that the Zulip server trusts. The relay speaks plain HTTP, so put a proxy such as Caddy in front
- Root access to the Zulip server, version 12.0 or later
- For iPhones: an Apple developer account. For Android: a Firebase project
- To build the apps yourself, since the key of your relay is part of them

## 1. Keys

Run all of this in `services/push-relay`:

```sh
docker compose build
mkdir -p config
docker compose run --rm --no-deps relay new-key
```

This prints two keys. The secret one goes into the configuration of the relay, the public one into the apps.

**Apple.** In the [developer portal](https://developer.apple.com/account), under Keys, make a key with "Apple Push Notifications service". Save the `.p8` file as `config/apns.p8`; Apple offers it only once. Note the key ID, and the team ID from the Membership page.

**Google.** In the [Firebase console](https://console.firebase.google.com), make a project and add an Android app with the package name `com.zooslick.app`. Then, under Project settings, Service accounts, choose "Generate new private key", and save the file as `config/firebase.json`.

You can leave out either of them, and its part in the configuration.

**Zulip.** On the Zulip server, read its ID and key:

```sh
sudo grep zulip_org_ /etc/zulip/zulip-secrets.conf
```

If they are missing, `sudo /home/zulip/deployments/current/scripts/setup/generate_secrets.py --production` adds them. In Docker, run the same inside the container.

## 2. Configuration

Write `config/relay.json`:

```json
{
  "listen": "0.0.0.0:8080",
  "database": "/data/relay.db",
  "servers": { "<zulip_org_id>": "<zulip_org_key>" },
  "registration_keys": ["<the secret key of the relay>"],
  "apns": { "key_file": "/config/apns.p8", "key_id": "<key ID>", "team_id": "<team ID>" },
  "fcm": { "service_account_file": "/config/firebase.json" }
}
```

`servers` can have several. Only these can use the relay.

An app that Xcode installs gets its notifications from Apple's test service, one from TestFlight or the App Store from the real one. For the first, add `"url": "https://api.sandbox.push.apple.com"` to `apns`. One relay serves only one of the two.

These files are secrets. On Linux, let only the relay read them. Leave the folder itself readable, or Docker cannot build the next version:

```sh
sudo chown 10001 config/*
sudo chmod 600 config/*
```

## 3. Start

```sh
docker compose up -d --wait
curl http://127.0.0.1:8080/health
```

The answer is `ok`. `docker compose logs` shows the public key again, and what is missing in the configuration.

Then the proxy. With Caddy, which gets a certificate by itself, this is the whole `Caddyfile`:

```
relay.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Check it from the Zulip server: `curl https://relay.example.com/health`.

## 4. The Zulip server

In `/etc/zulip/settings.py`:

```python
ZULIP_SERVICES_URL = "https://relay.example.com"
ZULIP_SERVICE_PUSH_NOTIFICATIONS = True
ZULIP_SERVICE_SUBMIT_USAGE_STATISTICS = False
```

Then `sudo -u zulip /home/zulip/deployments/current/scripts/restart-server`. With Docker, set `SETTING_ZULIP_SERVICES_URL` and so on in the environment instead.

**Zulip's own mobile apps get no notifications from this server any more**, because a server uses only one push service. Do not run `manage.py register_server`: that is for Zulip's service.

Zulip refuses to send requests to private addresses. If the relay has one, add its network to `/etc/zulip/zulip.conf` and run `scripts/zulip-puppet-apply`:

```ini
[http_proxy]
allow_ranges = 10.0.0.0/8
```

## 5. The apps

The public key of the relay goes into both:

- iOS: `RELAY_PUBLIC_KEY` in `apps/ios/project.yml`, and your team as `DEVELOPMENT_TEAM`. Register the app group `group.com.zooslick.app` and turn on push notifications for `com.zooslick.app` in the developer portal. Remove the lines `CODE_SIGN_IDENTITY` and `CODE_SIGNING_REQUIRED`
- Android: `relayPublicKey` in `apps/android/gradle.properties`. Download `google-services.json` from the Firebase console, under Project settings, General, into `apps/android/app/`

Then build and install the apps. In Zooslick, Settings, Notifications says whether the server sends to this phone, and sends a test.

## Backup

Back up the `config` folder. Without the secret key of the relay, phones cannot register again until they have an app with a new key, and Apple does not give out the `.p8` file twice.

The database in the volume `data` holds the devices. To copy it while the relay runs, on a machine with `sqlite3`:

```sh
sudo sqlite3 "$(docker volume inspect -f '{{.Mountpoint}}' push-relay_data)/relay.db" ".backup relay-backup.db"
```

If it is lost, phones get no notifications until they register again, which the apps do within 30 days.

## New keys

- **Relay.** Make another one with `new-key` and add it to `registration_keys` after the old one. Put the new public key into the apps. Remove the old secret when nobody has an older app any more. Phones that are registered need nothing
- **Apple.** Make a second key in the portal, change `key_file` and `key_id`, restart, then revoke the old one
- **Google.** Generate another private key, replace `firebase.json`, restart, then delete the old one in the Google Cloud console
- **Zulip.** Change `zulip_org_key` in `/etc/zulip/zulip-secrets.conf` and in `servers`, then restart both. `manage.py register_server --rotate-key` does not work with this relay

`docker compose restart` applies a changed configuration.

## Updates

```sh
git pull
docker compose up -d --build --wait
```

## When nothing arrives

| What you see | What it means |
|---|---|
| "not set up for notifications to Zooslick" in the app | The Zulip server still uses Zulip's push service, or the app has the public key of another relay |
| `UNAUTHORIZED` in the logs of Zulip | The ID or key in `servers` is not that of the server |
| `REQUEST_EXPIRED`, or nothing in the logs of the relay | The Zulip server cannot reach the relay: DNS, certificate, or a private address |
| `BadDeviceToken` in the logs of the relay | An app from Xcode with the real service of Apple, or the other way round |
| A notification that says only "New notification" | The app could not decrypt it. Open the app once |
