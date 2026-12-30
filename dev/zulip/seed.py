"""Runs inside the Zulip container, started by seed.sh.

The bulk messages use Zulip's internal functions because they are backdated and the
API rate limit would make them slow. Everything else goes through the public API.
"""

import json
import random
import struct
import time
import zlib

import requests
import urllib3

from zerver.actions.create_realm import do_create_realm
from zerver.actions.create_user import do_create_user
from zerver.actions.message_send import check_message, do_send_messages
from zerver.lib.addressee import Addressee
from zerver.models import Message, Realm, Stream, UserProfile
from zerver.models.clients import get_client

PASSWORD = "zooslack-dev-password"  # test server only, reachable from this machine only
DONE = "Seed complete"
DAY = 86400

urllib3.disable_warnings()  # loopback inside the container
rng = random.Random(1)

realm = Realm.objects.filter(string_id="").first() or do_create_realm(string_id="", name="Zooslack Dev")
users = {}
for name, role in [
    ("alice", UserProfile.ROLE_REALM_OWNER),
    ("bob", UserProfile.ROLE_MEMBER),
    ("carol", UserProfile.ROLE_MODERATOR),
    ("dave", UserProfile.ROLE_GUEST),
    ("erin", UserProfile.ROLE_MEMBER),
]:
    email = f"{name}@zooslack.test"
    users[name] = UserProfile.objects.filter(realm=realm, delivery_email=email).first() or do_create_user(
        email, PASSWORD, realm, name.title(), role=role, acting_user=None
    )
alice, bob, carol, dave, erin = users.values()


def api(user, method, path, files=None, **fields):
    data = {k: v if isinstance(v, str) else json.dumps(v) for k, v in fields.items()}
    response = requests.request(
        method,
        f"https://localhost/api/v1/{path}",
        headers={"Host": "zulip.localhost:8443"},
        auth=(user.delivery_email, user.api_key),
        verify=False,
        timeout=30,
        files=files,
        **({"params": data} if method == "GET" else {"data": data}),
    )
    body = response.json()
    if body["result"] != "success":
        raise SystemExit(f"{method} {path}: {body}")
    return body


# Tests share these people and run at the same time, so one would find the drafts of another.
# Tests of drafts use Erin.
for user in (alice, bob, carol, dave):
    api(user, "PATCH", "settings", enable_drafts_synchronization=False)

groups = {g["name"]: g["id"] for g in api(alice, "GET", "user_groups")["user_groups"]}
everyone, admins, nobody = (groups[f"role:{n}"] for n in ("everyone", "administrators", "nobody"))

if "makers" not in groups:
    members = [alice.id, bob.id]
    api(alice, "POST", "user_groups/create", name="makers", description="Those who make things", members=members)

# People allowed at organization level can move messages in every channel, so that
# setting is narrowed here and opened again per channel.
api(alice, "PATCH", "realm", can_move_messages_between_topics_group={"new": admins})

team = [alice, bob, carol, dave]
channels = {
    "general": ([*team, erin], {"topics_policy": "allow_empty_topic"}),
    "inherit-policy": (team, {"topics_policy": "inherit"}),
    "topics-required": (team, {"topics_policy": "disable_empty_topic"}),
    "chat-only": (team, {"topics_policy": "empty_topic_only"}),
    "private-team": ([alice, bob], {"invite_only": True}),
    "no-moving": (team, {"can_move_messages_within_channel_group": nobody}),
    "no-new-topics": (team, {"can_create_topic_group": admins}),
    "moderation": ([alice, carol], {"invite_only": True}),
}
for name, (members, settings) in channels.items():
    settings = {"can_move_messages_within_channel_group": everyone, **settings}
    # Zulip makes "general" itself for a new organization, so it only needs the settings.
    if stream := Stream.objects.filter(realm=realm, name=name).first():
        changes = {k: {"new": v} if k.endswith("_group") else v for k, v in settings.items() if k != "invite_only"}
        api(alice, "PATCH", f"streams/{stream.id}", **changes)
    if "topics_policy" in settings:
        settings["topics_policy"] = json.dumps(settings["topics_policy"])  # POST wants quotes, PATCH does not
    api(
        alice,
        "POST",
        "users/me/subscriptions",
        subscriptions=[{"name": name, "description": f"Test channel: {name}"}],
        principals=[u.id for u in members],
        send_new_subscription_messages=False,
        **settings,
    )

# or nobody can report a message
moderation = Stream.objects.get(realm=realm, name="moderation").id
api(alice, "PATCH", "realm", moderation_request_channel_id=moderation)

WORDS = "deploy review invoice login cache mobile design budget release bug customer server backup meeting".split()


def sentence():
    return " ".join(rng.choices(WORDS, k=rng.randint(4, 24))).capitalize() + "."


def body(i):
    extras = {
        7: "\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```",
        11: "\n\n* first\n* second\n* third",
        13: " @**Bob**",
        17: " :tada:",
        19: "\n\n```spoiler Details\nHidden text\n```",
        23: " **bold** *italic* ~~gone~~ `code` https://zulip.com",
    }
    return sentence() + next((x for n, x in extras.items() if i % n == 0), "")


def png():
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    pixels = b"".join(b"\0" + bytes([18, 100, 163]) * 320 for _ in range(200))
    header = struct.pack(">IIBBBBB", 320, 200, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b"")


def seed_messages():
    topics = [f"{rng.choice(WORDS)} {rng.choice(WORDS)} {n}" for n in range(1, 61)]
    targets = [("general", "")] * 600 + [("general", t) for t in topics] * 15
    targets += [("topics-required", f"task {n % 5}") for n in range(100)]
    targets += [("chat-only", "")] * 100 + [("private-team", "plans")] * 50
    targets += [("inherit-policy", "")] * 50 + [("no-moving", "")] * 50 + [("no-new-topics", "")] * 50
    targets += [("dm", (alice, bob))] * 60 + [("dm", (alice, bob, carol))] * 40
    rng.shuffle(targets)

    client = get_client("ZooslackSeed")
    streams = {s.name: s for s in Stream.objects.filter(realm=realm, name__in=channels)}
    start, step = time.time() - 30 * DAY, 30 * DAY / (len(targets) + 1)
    batch = []
    for i, (where, what) in enumerate(targets, 1):
        if where == "dm":
            sender, to = rng.choice(what), Addressee.for_user_ids([u.id for u in what], realm)
        else:
            # only admins may start a topic in no-new-topics
            senders = [alice] if where == "no-new-topics" else channels[where][0]
            sender, to = rng.choice(senders), Addressee.for_stream(streams[where], what)
        batch.append(
            check_message(
                sender, client, to, body(i), realm, forged=True, forged_timestamp=start + i * step,
                disable_external_notifications=True, no_previews=True,
            )
        )
        if len(batch) == 100 or i == len(targets):
            do_send_messages(batch)
            batch = []

    def say(user, content, topic=""):
        return api(user, "POST", "messages", type="channel", to="general", topic=topic, content=content)["id"]

    link = api(bob, "POST", "user_uploads", files={"file": ("blue.png", png(), "image/png")})["url"]
    image = say(bob, f"[blue.png]({link})")
    say(carol, "/poll Lunch?\nPho\nPizza")
    say(alice, "😀🎉")
    for user, emoji in [(alice, "tada"), (carol, "tada"), (dave, "heart")]:
        api(user, "POST", f"messages/{image}/reactions", emoji_name=emoji)
    api(alice, "POST", "messages", type="direct", to=[alice.id], content=DONE)


seeded = Message.objects.filter(realm=realm, sending_client__name="ZooslackSeed")
done = Message.objects.filter(realm=realm, sender=alice, content=DONE).exists()
if seeded.exists() and not done:
    raise SystemExit("An earlier run stopped half way. Reset with: docker compose down -v")
if not done:
    seed_messages()

messages = Message.objects.filter(realm=realm, sender__in=users.values())
print("users", UserProfile.objects.filter(realm=realm, is_bot=False).count())
print("channels", Stream.objects.filter(realm=realm, name__in=channels).count())
print("messages", messages.count())
general = Stream.objects.get(realm=realm, name="general")
print("topics in general", messages.filter(recipient=general.recipient).exclude(subject="").values("subject").distinct().count())
