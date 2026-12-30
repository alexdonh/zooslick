#!/usr/bin/env bash
# Drives the desktop app and takes screenshots, without touching the mouse or the focus:
#
#   scripts/shot.sh name [arguments for the app] <<<'click label:"Sign in"'
#
# Reads driver commands (see gpui_kit::driver), then saves target/shots/name-{light,dark}.png.
# Data goes to target/shots/data unless ZOOSLACK_DATA_DIR is set.
set -euo pipefail
cd "$(dirname "$0")/.."

name=${1:?usage: shot.sh name [arguments] < commands}
shift
shots=$PWD/target/shots
export ZOOSLACK_DATA_DIR=${ZOOSLACK_DATA_DIR:-$shots/data}
export GPUI_KIT_DRIVER_SIZE=${GPUI_KIT_DRIVER_SIZE:-1280x820}
export ZOOSLACK_DEV_KEYS=${ZOOSLACK_DEV_KEYS:-$ZOOSLACK_DATA_DIR}
export ZOOSLACK_DEV_CA=${ZOOSLACK_DEV_CA:-$PWD/dev/zulip/certs/ca.crt}
mkdir -p "$shots" "$ZOOSLACK_DATA_DIR"

cargo build -q -p zooslack-desktop --features driver
{
    cat
    for theme in light dark; do
        printf 'appearance %s\nwait 300\nscreenshot "%s"\n' "$theme" "$shots/$name-$theme.png"
    done
    echo quit
} | GPUI_KIT_DRIVER=stdin target/debug/zooslack-desktop "$@" | tee "$shots/$name.log"
! grep -q '"ok":false' "$shots/$name.log"
