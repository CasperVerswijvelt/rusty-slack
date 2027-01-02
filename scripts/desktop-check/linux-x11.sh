# The X11 steps, run by ./linux inside its own session bus.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/linux-common.sh"
export DISPLAY=:99

Xvfb "$DISPLAY" -screen 0 1400x900x24 >"$OUT/xvfb.log" 2>&1 &
xvfb=$!
until_ok 10 xdpyinfo
openbox >"$OUT/openbox.log" 2>&1 &
openbox=$!
# An unlocked keyring and accessibility, as a desktop session has them.
printf '\n' | gnome-keyring-daemon --unlock --components=secrets >/dev/null
enable_a11y
until_ok 5 xprop -root _NET_SUPPORTING_WM_CHECK

host=''
host_start() {
  /usr/bin/python3 "$here/sni-host.py" serve >>"$OUT/sni-host.log" 2>&1 &
  host=$!
  until_ok 10 /usr/bin/python3 "$here/sni-host.py" ready
}
host_stop() {
  [ -n "$host" ] && kill "$host" && wait "$host" 2>/dev/null
  host=''
}

shot() { import -window root "$OUT/$1.png"; }
# The app's windows, oldest first; the first is the main one.
windows() { xdotool search --onlyvisible --name 'Rusty Slack$' 2>/dev/null; }
window_count() { [ "$(windows | wc -l)" -eq "$1" ]; }
main_window() { windows | head -1; }
# geometry <window>: sets x y width height of the client area, in screen pixels.
geometry() {
  eval "$(xwininfo -id "$1" | awk '/Absolute upper-left X/{print "x="$4}
    /Absolute upper-left Y/{print "y="$4} /Width:/{print "width="$2} /Height:/{print "height="$2}')"
}
size() {
  geometry "$wid"
  echo "${width}x$height at $x,$y"
}
min_size() { xprop -id "$wid" WM_NORMAL_HINTS | awk '/minimum size/{print $5, $7}'; }
press() {
  xdotool windowactivate --sync "$wid" 2>/dev/null
  xdotool key --clearmodifiers "$1"
  sleep 1
}
# click_node <button> <role-regex> <name-regex> [held key]: clicks the first matching node.
click_node() {
  local at
  at=$(a11y find "$2" "$3") || return 1
  note "click $at"
  [ -n "${4:-}" ] && xdotool keydown "$4"
  xdotool mousemove ${at%% #*} click "$1"
  [ -n "${4:-}" ] && xdotool keyup "$4"
  sleep 1.5
}

launch() {
  start_app "${1:-x11}"
  until_ok 30 window_count 1 || { why="no window in 30 s"; return 1; }
  wid=$(main_window)
  sleep 4
  alive || { why="the process ended"; return 1; }
}

s_hints() {
  note "size $(size)"
  note "$(xprop -id "$wid" _NET_FRAME_EXTENTS)"
  note "$(xprop -id "$wid" _MOTIF_WM_HINTS)"
  note "minimum size $(min_size)"
  [ -n "$(min_size)" ] || { why="no minimum size hint"; return 1; }
}
s_one_title_bar() {
  local top
  top=$(xprop -id "$wid" _NET_FRAME_EXTENTS | awk -F'[=,]' '{print $4+0}')
  [ "$top" -eq 0 ] || { why="a ${top}px window manager title bar above the app's own bar"; return 1; }
}
# The app's title bar, 40 px at 100%: a point of it right of the search field, clear of controls.
bar_point() {
  geometry "$wid"
  bx=$((x + width * 4 / 5)) by=$((y + 20))
}
# drag <x> <y> <dx> <dy>: presses at x,y, moves in steps and releases.
drag() {
  local i
  xdotool mousemove "$1" "$2"
  sleep 0.5
  xdotool mousedown 1
  for i in 1 2 3 4 5; do
    xdotool mousemove $(($1 + $3 * i / 5)) $(($2 + $4 * i / 5))
    sleep 0.1
  done
  xdotool mouseup 1
  sleep 1.5
}
s_drag_bar() {
  local ox oy
  bar_point
  ox=$x oy=$y
  drag "$bx" "$by" 60 40
  geometry "$wid"
  note "dragged by 60,40: $ox,$oy -> $x,$y"
  [ "$x" -ne "$ox" ] && [ "$y" -ne "$oy" ] || { why="the window did not move"; return 1; }
  bar_point
  drag "$bx" "$by" -60 -40
}
s_edge_resize() {
  local before
  geometry "$wid"
  before=$width
  drag $((x + width - 2)) $((y + height / 2)) -100 0
  geometry "$wid"
  note "right edge dragged by -100: width $before -> $width"
  [ "$width" -lt "$before" ] || { why="the width did not change"; return 1; }
  drag $((x + width - 2)) $((y + height / 2)) 100 0
}
s_bar_double_click() {
  bar_point
  xdotool mousemove "$bx" "$by" click --repeat 2 --delay 100 1
  sleep 2
  note "after a double click on the bar: $(size)"
  geometry "$wid"
  [ "$width" -ge 1390 ] || { why="not maximised: ${width}x$height"; return 1; }
}
s_bar_right_click() {
  bar_point
  shot menu-before
  xdotool mousemove "$bx" "$by" click 3
  sleep 1.5
  shot menu-after
  local differ
  differ=$(compare -metric AE "$OUT/menu-before.png" "$OUT/menu-after.png" null: 2>&1)
  rm "$OUT/menu-before.png" "$OUT/menu-after.png"
  if ! xprop -root _NET_SUPPORTED | grep -q _GTK_SHOW_WINDOW_MENU; then
    note "recorded only: the window manager offers no window menu"
    return 0
  fi
  [ "${differ%% *}" != 0 ] || { why="no menu on a right click"; return 1; }
}
s_below_minimum() {
  local mw mh
  read -r mw mh <<<"$(min_size)"
  xdotool windowsize "$wid" 300 300
  sleep 2
  note "asked 300x300, got $(size), minimum ${mw}x$mh"
  geometry "$wid"
  [ "$width" -ge "${mw:-0}" ] && [ "$height" -ge "${mh:-0}" ] ||
    { why="stayed ${width}x$height, below the minimum ${mw}x$mh"; return 1; }
}
s_tile_left() {
  wmctrl -i -r "$wid" -b add,maximized_vert
  wmctrl -i -r "$wid" -e 0,0,-1,700,-1
  sleep 2
  local half
  read -r half _ <<<"$(min_size)"
  [ "$half" -gt 700 ] && note "the minimum width $half is more than half the screen, 700"
  [ "$half" -gt 700 ] || half=700
  note "left half: $(size)"
  geometry "$wid"
  alive && [ "$x" -le 10 ] && [ "$width" -le "$half" ] && [ "$height" -ge 800 ] ||
    { why="not on the left half: ${width}x$height at $x,$y"; return 1; }
}
s_maximise() {
  wmctrl -i -r "$wid" -b add,maximized_vert,maximized_horz
  sleep 2
  note "maximised: $(size)"
  geometry "$wid"
  [ "$width" -ge 1390 ] && [ "$height" -ge 850 ] || { why="only ${width}x$height"; return 1; }
}
zoom() { # <label> <chord> <times>
  local before after
  before=$(min_size)
  shot "zoom-before"
  for _ in $(seq "$3"); do press "$2"; done
  shot "zoom-after"
  after=$(min_size)
  note "$1: minimum $before -> $after, size $(size)"
  local differ
  differ=$(compare -metric AE "$OUT/zoom-before.png" "$OUT/zoom-after.png" null: 2>&1)
  rm "$OUT/zoom-before.png" "$OUT/zoom-after.png"
  [ "${differ%% *}" != 0 ] || { why="the picture did not change"; return 1; }
}
s_preferences() {
  press ctrl+comma
  a11y find 'dialog|heading|label|static|panel' 'Preferences' >/dev/null ||
    { why="no Preferences in the accessibility tree"; return 1; }
}
s_context_menu() {
  click_node 3 'article' ', [0-9]+:[0-9]+, ' || { why="no message found"; return 1; }
  a11y find 'menu item' '.' >/dev/null || { why="no menu item in the tree"; return 1; }
}
s_conversation_window() {
  click_node 1 '.' '^#? ?random($|,)' ctrl || { why="no sidebar row 'random'"; return 1; }
  until_ok 10 window_count 2 || { why="no second window"; return 1; }
  sleep 3
  local other
  other=$(windows | tail -1)
  note "second window: $(xwininfo -id "$other" | grep -E 'xwininfo|geometry' | tr '\n' ' ')"
}
s_tree() {
  a11y dump >"$OUT/a11y.txt" || { why="no application on the accessibility bus"; return 1; }
  note "tree: $(wc -l <"$OUT/a11y.txt") nodes, $(grep -c UNNAMED "$OUT/a11y.txt") unnamed controls"
}
close_window() { wmctrl -i -c "$wid"; }
s_close_to_tray() {
  a11y_host_items
  click_node 1 'button' '^Close' || { why="no close button on the bar"; return 1; }
  until_ok 10 window_count 0 || { why="the window is still there"; return 1; }
  sleep 1
  alive || { why="the process ended"; return 1; }
}
a11y_host_items() { note "tray items: $(/usr/bin/python3 "$here/sni-host.py" menu 2>&1 | tr '\n' ' ')"; }
s_tray_activate() {
  alive || { why="the process is gone"; return 1; }
  /usr/bin/python3 "$here/sni-host.py" activate || { why="no tray item to activate"; return 1; }
  until_ok 10 window_count 1 || { why="Activate did not bring the window back"; return 1; }
  wid=$(main_window)
  sleep 2
}
s_tray_host_lost() {
  alive || { why="the process is gone"; return 1; }
  close_window
  until_ok 10 window_count 0 || { why="the window did not close"; return 1; }
  host_stop
  until_ok 20 window_count 1 || { why="no window 20 s after the tray host went"; return 1; }
  wid=$(main_window)
  sleep 2
}
s_close_without_tray() {
  launch no-tray || return 1
  close_window
  reap 10 || { why="the process is still running without a tray"; return 1; }
  note "exit $status"
}
# ends_by <label> <signal>: the signal ends the app with status 0, after the quit cleanup.
ends_by() {
  kill -"$2" "$pid"
  reap 5 || { why="still running 5 s after SIG$2"; return 1; }
  note "exit $status"
  [ "$status" -eq 0 ] || { why="killed by the signal (exit $status): no quit cleanup ran"; return 1; }
  cleaned "$1"
}
# The line a debug demo prints at the end of the quit cleanup.
cleaned() {
  grep -q 'rusty-slack: quit cleanup done' "$OUT/app-$1.log" || { why="no quit cleanup ran"; return 1; }
}
s_sigterm() { launch sigterm && ends_by sigterm TERM; }
# A script's `&` starts the app with SIGINT ignored, which the app leaves so: put it back first.
s_sigint() {
  /usr/bin/python3 -I -c 'import os, signal, sys
signal.signal(signal.SIGINT, signal.SIG_DFL)
os.execv(sys.argv[1], sys.argv[1:])' "$APP" >>"$OUT/app-sigint.log" 2>&1 &
  pid=$!
  until_ok 30 window_count 1 || { why="no window in 30 s"; return 1; }
  sleep 4
  note "$(grep SigIgn "/proc/$pid/status" | tr '\t' ' ')"
  ends_by sigint INT
}
s_sighup() {
  launch sighup || return 1
  note "$(grep SigIgn "/proc/$pid/status" | tr '\t' ' ')"
  ends_by sighup HUP
}
# As under nohup: a hangup the app was started to ignore stays ignored.
s_sighup_ignored() {
  (trap '' HUP && exec "$APP") >>"$OUT/app-nohup.log" 2>&1 &
  pid=$!
  until_ok 30 window_count 1 || { why="no window in 30 s"; return 1; }
  sleep 4
  kill -HUP "$pid"
  sleep 3
  alive || { why="SIGHUP ended an app started with it ignored"; return 1; }
  ends_by nohup TERM
}
s_sigterm_in_tray() {
  launch sigterm-tray || return 1
  sleep 2
  close_window
  until_ok 10 window_count 0 || { why="the window did not close"; return 1; }
  sleep 1
  alive || { why="closing ended the app: no tray to hide to"; return 1; }
  ends_by sigterm-tray TERM
}
# Preferences > Advanced turns the tray icon off: closing then ends the app.
s_tray_off() {
  launch tray-off || return 1
  press ctrl+comma
  click_node 1 '.' '^Advanced$' || { why="no Advanced tab in Preferences"; return 1; }
  geometry "$wid"
  # The switch is the last section of the tab.
  xdotool mousemove $((x + width / 2)) $((y + height / 2)) click --repeat 30 --delay 30 5
  sleep 1
  click_node 1 '.' '^Show tray icon' || { why="no tray icon switch"; return 1; }
  press Escape
  close_window
  reap 10 || { why="still running without its tray icon"; return 1; }
  note "exit $status"
  cleaned tray-off
}
s_ctrl_q() {
  launch quit || return 1
  press ctrl+q
  reap 10 || { why="still running after Ctrl+Q"; return 1; }
  note "exit $status"
  [ "$status" -eq 0 ] || { why="exit $status"; return 1; }
}

# The sound server of a desktop, with no hardware: a null sink, its monitor the microphone.
sound_start() {
  pulseaudio --start --exit-idle-time=-1 >>"$OUT/pulse.log" 2>&1 &&
    pactl load-module module-null-sink sink_name=null >>"$OUT/pulse.log" 2>&1 &&
    pactl set-default-sink null && pactl set-default-source null.monitor
}
# The newest voice recording of the running demo.
recording() { ls -t "${TMPDIR:-/tmp}"/rusty-slack-demo-"$pid"*/recordings/*.wav 2>/dev/null | head -1; }
# Records through the app's real recorder, checks the file, plays it, then cuts a second one
# short with a kill and notes what GStreamer still reads of it.
s_voice() {
  sound_start || { why="no sound server, see pulse.log"; return 1; }
  RUSTY_SLACK_DEMO_DEVICES=1 launch voice || return 1
  click_node 1 'button' '^Record audio clip' || { why="no enabled record button"; return 1; }
  # Long enough that its playback can be caught under way.
  sleep 4
  shot voice-recording
  click_node 1 'button' '^Stop recording' || { why="not recording"; return 1; }
  local file
  file=$(recording)
  [ -n "$file" ] || { why="no .wav file"; return 1; }
  local said fits
  said=$(/usr/bin/python3 -I -c 'import sys, wave
w = wave.open(sys.argv[1])
s = w.getnframes() / w.getframerate()
print(f"wav: {w.getnchannels()} channel, {w.getframerate()} Hz, {8 * w.getsampwidth()} bit, {s:.1f} s")
sys.exit(not 1 <= s <= 15)' "$file" 2>&1)
  fits=$?
  note "$said"
  [ "$fits" -eq 0 ] || { why="the file does not hold 1 to 15 s"; return 1; }
  click_node 1 'button' '^Play voice clip' || { why="no play button"; return 1; }
  # The first playback waits for GStreamer to look through its plugins.
  until_ok 20 a11y find 'slider' 'Position, 0:0[1-9] of' ||
    { note "$(a11y dump | grep -E 'Position|Can.t play|voice clip' | tr -s ' ' | tr '\n' ';')"
      why="the preview does not play"; return 1; }
}
# Another window takes the focus and covers the app. X11 never says that a window is covered, so
# the focus is what stops the recording.
s_voice_covered() {
  alive || { why="the process is gone"; return 1; }
  click_node 1 'button' '^Remove voice clip' || { why="no bin"; return 1; }
  click_node 1 'button' '^Record audio clip' || { why="no record button"; return 1; }
  sleep 2
  xmessage -title desktop-check-cover -geometry 1400x900+0+0 'covering the app' &
  local cover=$! other
  until_ok 10 xdotool search --onlyvisible --name '^desktop-check-cover$' ||
    { why="no covering window"; kill "$cover"; return 1; }
  other=$(xdotool search --onlyvisible --name '^desktop-check-cover$' | head -1)
  xdotool windowactivate --sync "$other"
  sleep 2
  kill "$cover"
  wait "$cover" 2>/dev/null
  sleep 1
  a11y find 'button' '^Play voice clip' >/dev/null || { why="still recording when covered"; return 1; }
  local file
  file=$(recording)
  grep -q '"finished":true' "${file%.wav}.json" || { why="the recording was not kept"; return 1; }
}
s_voice_cut_short() {
  alive || { why="the process is gone"; return 1; }
  click_node 1 'button' '^Remove voice clip' || { why="no bin"; return 1; }
  click_node 1 'button' '^Record audio clip' || { why="no record button"; return 1; }
  sleep 3
  local file copy="$OUT/cut-short.wav"
  file=$(recording)
  [ -n "$file" ] || { why="no .wav file"; return 1; }
  kill -KILL "$pid"
  wait "$pid" 2>/dev/null
  pid=''
  cp "$file" "$copy"
  note "cut short: $(stat -c %s "$copy") bytes, header says $(od -An -tu4 -j40 -N4 "$copy" | tr -d ' ') of data"
  gst-launch-1.0 -q filesrc location="$copy" ! wavparse ! audioconvert ! \
    filesink location="$OUT/cut-short.raw" >"$OUT/gst.log" 2>&1
  local gst=$?
  note "recorded only: GStreamer reads $(stat -c %s "$OUT/cut-short.raw" 2>/dev/null || echo 0) bytes of samples from it (exit $gst)"
  rm -f "$OUT/cut-short.raw" "$copy"
}

host_start || note "the tray host did not start"
step launch launch
if alive; then
  step window-hints s_hints
  step one-title-bar s_one_title_bar
  step drag-bar s_drag_bar
  step edge-resize s_edge_resize
  step bar-double-click s_bar_double_click
  wmctrl -i -r "$wid" -b remove,maximized_vert,maximized_horz
  sleep 1
  step bar-right-click s_bar_right_click
  press Escape
  step tree s_tree
  step context-menu s_context_menu
  press Escape
  step conversation-window s_conversation_window
  for other in $(windows | tail -n +2); do wmctrl -i -c "$other"; done
  until_ok 5 window_count 1
  step preferences s_preferences
  press Escape
  step zoom-in zoom "in twice" ctrl+plus 2
  step zoom-out zoom out ctrl+minus 1
  press ctrl+0
  step below-minimum s_below_minimum
  step tile-left s_tile_left
  step maximise s_maximise
  step close-to-tray s_close_to_tray
  step tray-activate s_tray_activate
  step tray-host-lost s_tray_host_lost
fi
stop_app
host_stop
host_start || note "the tray host did not start"
step sigterm-in-tray s_sigterm_in_tray
stop_app
step tray-off s_tray_off
stop_app
host_stop
step close-without-tray s_close_without_tray
stop_app
step sigterm s_sigterm
stop_app
step sigint s_sigint
stop_app
step sighup s_sighup
stop_app
step sighup-ignored s_sighup_ignored
stop_app
step ctrl-q s_ctrl_q
stop_app
step voice-recording s_voice
step voice-covered s_voice_covered
step voice-cut-short s_voice_cut_short
stop_app
pulseaudio --kill 2>/dev/null

kill "$openbox" "$xvfb" 2>/dev/null
wait 2>/dev/null
[ "$fails" -eq 0 ]
