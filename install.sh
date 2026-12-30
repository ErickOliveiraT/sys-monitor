#!/usr/bin/env bash
# Installs sys-monitor for the current user and starts it at login.
# Usage: ./install.sh [--uninstall]
set -euo pipefail
cd "$(dirname "$0")"

bin="$HOME/.local/bin/sys-monitor"
autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/sys-monitor.desktop"

case "${1:-}" in
  --uninstall)
    rm -f "$bin" "$autostart"
    echo "Removed. Configuration and saved position were kept."
    exit ;;
  "") ;;
  *) echo "Usage: $0 [--uninstall]" >&2; exit 2 ;;
esac

cargo build --release --locked
install -Dm755 target/release/sys-monitor "$bin"
mkdir -p "$(dirname "$autostart")"
cat > "$autostart" <<EOF
[Desktop Entry]
Type=Application
Name=sys-monitor
Comment=Widget showing CPU, memory and disk usage
Comment[pt]=Widget com uso de CPU, memória e disco
Exec="$bin"
Terminal=false
EOF
echo "Installed to $bin; it will start at your next login."
echo "To open it now: setsid $bin >/dev/null 2>&1 &"
