#!/usr/bin/env bash
# Launches the spike, measures memory with the window open and after it is closed to the tray.
# Counts the app process plus the WebKit helper processes it started (macOS).
set -uo pipefail
bin="$(dirname "$0")/../../target/release/tauri-ram-spike"
webkit() { ps -axo pid=,comm= | awk '/com.apple.WebKit/ {print $1}' | sort; }
before=$(webkit)
mem() { # pid → "rss_mb footprint_mb"
  local rss fp
  rss=$(ps -o rss= -p "$1" 2>/dev/null | awk '{printf "%.1f", $1/1024}')
  fp=$(footprint -p "$1" 2>/dev/null | awk '/phys_footprint:/ {v=$2; u=$3; if(u=="KB")v/=1024; if(u=="GB")v*=1024; printf "%.1f", v; exit}')
  echo "${rss:-0} ${fp:-?}"
}
report() {
  local label=$1 total_rss=0 total_fp=0
  echo "== $label"
  for p in $app $(comm -13 <(echo "$before") <(webkit)); do
    read -r r f < <(mem "$p")
    name=$(ps -o comm= -p "$p" 2>/dev/null | sed 's#.*/##')
    [[ -z "$name" ]] && continue
    printf "  %-40s rss %7s MB  footprint %7s MB\n" "$name" "$r" "$f"
    total_rss=$(echo "$total_rss + $r" | bc); [[ $f != "?" ]] && total_fp=$(echo "$total_fp + $f" | bc)
  done
  echo "  total: rss $total_rss MB, footprint $total_fp MB"
}
SPIKE_CLOSE_AFTER=8 "$bin" > "${TMPDIR:-/tmp}/spike.out" 2>&1 &
app=$!
sleep 5; report "window open, idle (t=5s)"
sleep "${TRAY_WAIT:-10}"; report "window closed, tray only (t=$((5 + ${TRAY_WAIT:-10}))s)"
cpu=$(ps -o %cpu= -p "$app"); echo "  app CPU while in tray: $cpu %"
kill "$app"; cat "${TMPDIR:-/tmp}/spike.out"
