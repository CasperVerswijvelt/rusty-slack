# Sourced by the two Linux sessions: steps, the app process and waiting. Needs APP, OUT, WORK.
n=0 fails=0 pid='' why=''
here=$(dirname "${BASH_SOURCE[0]}")

note() { echo "   $*" | tee -a "$OUT/results.txt"; }

# step <name> <function>: prints ok or FAIL (the function sets `why`) and takes NN-name.png.
step() {
  local name=$1 result
  shift
  n=$((n + 1))
  why=''
  if "$@"; then result="ok $name"; else
    result="FAIL $name: ${why:-failed}"
    fails=$((fails + 1))
  fi
  echo "$result" | tee -a "$OUT/results.txt"
  shot "$(printf %02d $n)-$name"
}

# until_ok <seconds> <command...>: retries the command four times a second.
until_ok() {
  local tries=$(($1 * 4))
  shift
  for _ in $(seq $tries); do
    "$@" >/dev/null 2>&1 && return 0
    sleep 0.25
  done
  return 1
}

alive() { [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; }
dead() { ! alive; }

# Accessibility on, as a screen reader would set it.
enable_a11y() {
  local prop
  for prop in IsEnabled ScreenReaderEnabled; do
    dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus \
      org.freedesktop.DBus.Properties.Set string:org.a11y.Status "string:$prop" \
      variant:boolean:true >/dev/null
  done
}
a11y() { /usr/bin/python3 "$here/atspi.py" "$@"; }

start_app() {
  "$APP" >>"$OUT/app-$1.log" 2>&1 &
  pid=$!
}

# Waits for the app to end and leaves its exit status in `status`.
reap() {
  until_ok "${1:-5}" dead || return 1
  status=0
  wait "$pid" 2>/dev/null || status=$?
  pid=''
}

stop_app() {
  if alive; then
    kill -KILL "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  pid=''
}
