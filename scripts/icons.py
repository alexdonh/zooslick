#!/usr/bin/env python3
"""Copies the Tabler icons the phones use out of an unpacked @tabler/icons package.

    npm pack @tabler/icons@3.64.0 && tar xzf tabler-icons-3.64.0.tgz
    scripts/icons.py package

Add a name to ICONS and run it again for a new icon; "-filled" takes the filled drawing.
"""
import json
import re
import shutil
import sys
from pathlib import Path

ICONS = """
adjustments-horizontal alarm alert-triangle arrow-bar-to-up arrow-down arrow-left at ball-football
bell bell-filled bell-off bold bookmark bookmark-filled bookmark-off braces building bulb calendar calendar-time camera car
chart-bar check checks chevron-down chevron-left chevron-right chevron-up circle circle-check circle-check-filled circle-plus
clock code copy corner-up-right device-mobile dots dots-vertical edit eye eye-off file file-text filter
filter-filled flag folder gif hand-stop hash heart history home home-filled inbox info-circle italic key
link list list-check list-numbers lock logout message message-2-plus message-circle message-circle-filled
message-forward messages mood-empty mood-plus mood-smile movie note palette paperclip pencil
phone photo photo-off pin pinned-off plant-2 player-play-filled plus quote refresh search send send-2
settings slash source-code sparkles speakerphone square square-check square-check-filled strikethrough
tools-kitchen-2 trash typography user user-circle user-plus user-question users users-group video volume-off
world x zoom-in zoom-out zoom-reset
""".split()
MIRRORED = {"arrow-left", "chevron-left", "chevron-right", "corner-up-right", "list", "list-check", "list-numbers", "logout",
            "message-forward", "send", "send-2"}

ROOT = Path(__file__).resolve().parent.parent
ANDROID = ROOT / "apps/android/app/src/main/res/drawable"
IOS = ROOT / "apps/ios/Zooslick/Icons.xcassets"
VECTOR = """<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"{mirror}
    android:viewportWidth="24"
    android:viewportHeight="24">
{paths}</vector>
"""


def android(name: str, svg: str) -> str:
    odd = set(re.findall(r"<(\w+)", svg)) - {"svg", "path"}
    if odd:
        sys.exit(f"{name}: cannot draw {odd}")
    look = (
        'android:fillColor="#FF000000"'
        if name.endswith("-filled")
        else 'android:strokeColor="#FF000000" android:strokeWidth="2" '
        'android:strokeLineCap="round" android:strokeLineJoin="round"'
    )
    paths = "".join(f'    <path android:pathData="{d}" {look} />\n' for d in re.findall(r'<path[^>]* d="([^"]+)"', svg))
    mirror = '\n    android:autoMirrored="true"' if name in MIRRORED else ""
    return VECTOR.format(mirror=mirror, paths=paths)


def main() -> None:
    package = Path(sys.argv[1])
    ANDROID.mkdir(parents=True, exist_ok=True)
    for old in ANDROID.glob("tabler_*.xml"):
        old.unlink()
    shutil.rmtree(IOS, ignore_errors=True)
    IOS.mkdir(parents=True)
    info = {"info": {"author": "xcode", "version": 1}}
    (IOS / "Contents.json").write_text(json.dumps(info, indent=2) + "\n")
    for name in ICONS:
        kind, base = ("filled", name.removesuffix("-filled")) if name.endswith("-filled") else ("outline", name)
        svg = (package / "icons" / kind / f"{base}.svg").read_text()
        svg = re.sub(r"<!--.*?-->\s*", "", svg, flags=re.S).replace("currentColor", "#000")
        svg = re.sub(r'\s*<path stroke="none" d="M0 0h24v24H0z" fill="none" />', "", svg)
        (ANDROID / f"tabler_{name.replace('-', '_')}.xml").write_text(android(name, svg))
        folder = IOS / f"tabler-{name}.imageset"
        folder.mkdir()
        (folder / "icon.svg").write_text(svg)
        image = {"filename": "icon.svg", "idiom": "universal"}
        if name in MIRRORED:
            image["language-direction"] = "left-to-right"
        look = {"preserves-vector-representation": True, "template-rendering-intent": "template"}
        (folder / "Contents.json").write_text(json.dumps({"images": [image], **info, "properties": look}, indent=2) + "\n")


main()
