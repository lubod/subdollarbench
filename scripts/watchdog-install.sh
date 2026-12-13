#!/usr/bin/env bash
# R123 W4: run scripts/watchdog.sh every 15 minutes as a systemd *user* timer
# (sdb-watchdog.timer), at the lowest priority and capped at 10 % of a CPU.
#
#   scripts/watchdog-install.sh           install (or refresh) and start
#   scripts/watchdog-install.sh --remove  stop and remove
#
# The service is a oneshot that only reads runs/ and writes runs/watchdog/;
# an exit of 1 (alerts found) is not a unit failure. model-check.sh ignores
# this unit when it refuses to run beside other sdb-* units.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
if [[ "${1:-}" == "--remove" ]]; then
    systemctl --user disable --now sdb-watchdog.timer 2>/dev/null || true
    rm -f "$DIR/sdb-watchdog.timer" "$DIR/sdb-watchdog.service"
    systemctl --user daemon-reload
    echo "[watchdog-install] removed"
    exit 0
fi
mkdir -p "$DIR"
cat > "$DIR/sdb-watchdog.service" <<EOF
[Unit]
Description=subdollarbench watchdog (R123): read-only checks, status in runs/watchdog/

[Service]
Type=oneshot
WorkingDirectory=$ROOT
ExecStart=$ROOT/scripts/watchdog.sh
SuccessExitStatus=0 1
Nice=19
CPUQuota=10%
EOF
cat > "$DIR/sdb-watchdog.timer" <<EOF
[Unit]
Description=subdollarbench watchdog every 15 minutes (R123)

[Timer]
OnBootSec=5min
OnUnitActiveSec=15min

[Install]
WantedBy=timers.target
EOF
systemctl --user daemon-reload
systemctl --user enable --now sdb-watchdog.timer
echo "[watchdog-install] installed: $DIR/sdb-watchdog.{service,timer} -> $ROOT/scripts/watchdog.sh"
