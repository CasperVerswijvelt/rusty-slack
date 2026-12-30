# The Wayland launch, run by ./linux inside its own session bus. Weston headless has no input,
# so it checks that the window comes up and takes a picture of it.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/linux-common.sh"
unset DISPLAY

weston --backend=headless --renderer=pixman --socket=wayland-check --width=1400 --height=900 \
  --idle-time=0 --debug >"$OUT/weston.log" 2>&1 &
weston=$!
until_ok 10 test -S "$XDG_RUNTIME_DIR/wayland-check"
export WAYLAND_DISPLAY=wayland-check

# weston-screenshooter writes wayland-screenshot-<time>.png in its working directory.
shot() {
  local dir
  dir=$(mktemp -d "$WORK/shot.XXXXXX")
  if (cd "$dir" && timeout 20 weston-screenshooter >>"$OUT/screenshooter.log" 2>&1); then
    mv "$dir"/*.png "$OUT/$1.png"
  else
    note "no picture for $1: weston-screenshooter failed"
  fi
}

s_launch() {
  WAYLAND_DEBUG=1 "$APP" >"$OUT/app-wayland.log" 2>&1 &
  pid=$!
  until_ok 30 grep -q 'xdg_toplevel.*set_title' "$OUT/app-wayland.log" ||
    { why="no toplevel in 30 s"; return 1; }
  sleep 5
  alive || { why="the process ended"; return 1; }
  note "$(grep -oE '(set_title|set_app_id|set_min_size|set_window_geometry)\(.*' \
    "$OUT/app-wayland.log" | sort -u | head -8 | tr '\n' ' ')"
  note "server side decoration asked: $(grep -c 'zxdg_toplevel_decoration_v1.*set_mode' "$OUT/app-wayland.log")"
}

step wayland-launch s_launch
stop_app
# The protocol trace is long: keep what says something.
grep -vE '^\[[ 0-9.]+\]' "$OUT/app-wayland.log" >"$OUT/app-wayland-messages.log"
head -c 200000 "$OUT/app-wayland.log" >"$OUT/app-wayland-protocol.log"
rm "$OUT/app-wayland.log"
kill "$weston" 2>/dev/null
wait 2>/dev/null
[ "$fails" -eq 0 ]
