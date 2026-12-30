#!/usr/bin/env bash
# Instala o sys-monitor para o usuário atual e o inicia junto com a sessão.
# Uso: ./install.sh [--uninstall]
set -euo pipefail
cd "$(dirname "$0")"

bin="$HOME/.local/bin/sys-monitor"
autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/sys-monitor.desktop"

case "${1:-}" in
  --uninstall)
    rm -f "$bin" "$autostart"
    echo "Removido. Configuração e posição salva foram mantidas."
    exit ;;
  "") ;;
  *) echo "Uso: $0 [--uninstall]" >&2; exit 2 ;;
esac

cargo build --release --locked
install -Dm755 target/release/sys-monitor "$bin"
mkdir -p "$(dirname "$autostart")"
cat > "$autostart" <<EOF
[Desktop Entry]
Type=Application
Name=sys-monitor
Comment=Widget com uso de CPU, memória e disco
Exec="$bin"
Terminal=false
EOF
echo "Instalado em $bin; será iniciado no próximo login."
echo "Para abrir agora: setsid $bin >/dev/null 2>&1 &"
