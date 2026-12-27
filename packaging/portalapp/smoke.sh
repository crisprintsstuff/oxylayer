#!/usr/bin/env bash
# Dedicated Xvfb display, no window manager. Only run on our freshly built worker.
set -euo pipefail
version=$1
package="dist/oxylayer-$version-linux-x86_64.portalapp"
XDG_DATA_HOME=$(mktemp -d)
export XDG_DATA_HOME
export XDG_CONFIG_HOME="$XDG_DATA_HOME/config"
metadata="$XDG_DATA_HOME/oxyportal/tools/oxylayer/installed.json"
mkdir -p screenshots

launch() {
    local title=$1
    shift
    "$@" &
    pid=$!
    for i in {1..120}; do
        kill -0 "$pid"
        if window=$(xdotool search --all --onlyvisible --limit 1 --pid "$pid" --name "$title"); then
            return
        fi
        sleep 0.25
    done
    echo "Timed out waiting for $title" >&2
    return 1
}

stop() {
    kill "$pid"
    wait "$pid" || test "$?" = 143
    pid=""
}
trap 'if [[ -n "${pid:-}" ]]; then kill "$pid" || true; fi' EXIT

wait_for_editor() {
    local shot="screenshots/$1.png"
    # As in OxyPortal's smoke test, distinguish rendered sample art from the library.
    for i in {1..45}; do
        kill -0 "$pid"
        import -window "$window" "$shot"
        if test "$(identify -format '%k' "$shot")" -gt 5000; then
            echo "Rendered editor in $1"
            return
        fi
        sleep 1
    done
    echo "No editor frame in $1" >&2
    return 1
}

# Standalone must work on a clean profile without an installed worker.
launch OxyLayer target/dist/oxylayer-app
wait_for_editor standalone
stop
test ! -e "$metadata"

launch OxyPortal target/dist/oxyportal "$package"
# Find the mint Trust and install button in the pinned host's review dialog.
# Sample the left padding so text and differences in font height do not matter.
for i in {1..45}; do
    sleep 1
    kill -0 "$pid"
    import -window "$window" screenshots/review.png
    row=$(convert screenshots/review.png -crop 1x155+565+470 +repage -depth 8 txt:- |
        awk -F '[(,)]' '$3 >= 98 && $3 <= 108 && $4 >= 229 && $4 <= 239 && $5 >= 195 && $5 <= 205 && !found {
            print NR - 2; found=1
        }')
    if [[ -n "$row" ]]; then break; fi
done
if [[ -z "$row" ]]; then
    echo "OxyPortal did not show the local package approval button" >&2
    exit 1
fi
test ! -e "$metadata"
xdotool mousemove --window "$window" 565 "$((470 + row + 15))" sleep 0.25 click 1
wait_for_editor installed
grep -Fq "\"version\":\"$version\"" "$metadata"
digest=$(sha256sum target/dist/oxylayer-tool)
cmp target/dist/oxylayer-tool "$(dirname "$metadata")/${digest%% *}"
test -s "$XDG_DATA_HOME/oxyportal/oxylayer/preferences.json"
stop

# Restore from the verified installation with no archive argument.
launch OxyPortal target/dist/oxyportal
wait_for_editor restored
stop
