#!/usr/bin/env bash
# Install FlyHub's Linux extras after the deb/AppImage is in place.
#
# Not run by the package: the engine wants root and a kprobe, and a package that
# silently starts a root service making kernel probes is not something to ship
# without telling the user. So this is a separate, explicit step — and the app
# says so on the Triggers page when the engine is not there.
set -euo pipefail

BIN="${FLYHUB_BIN:-/usr/bin/flyhub}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ $EUID -ne 0 ]]; then
  echo "run with sudo: sudo $0" >&2
  exit 1
fi

if [[ ! -x "$BIN" ]]; then
  echo "FlyHub binary not found at $BIN" >&2
  echo "install the deb first, or set FLYHUB_BIN to the AppImage/binary path" >&2
  exit 1
fi

echo "==> udev rules"
install -Dm644 "$HERE/70-flyhub.rules" /etc/udev/rules.d/70-flyhub.rules
udevadm control --reload-rules
udevadm trigger --subsystem-match=hidraw || true

echo "==> trigger engine service"
install -Dm644 "$HERE/flyhub-engine.service" /etc/systemd/system/flyhub-engine.service
mkdir -p /var/lib/flyhub
chmod 755 /var/lib/flyhub
systemctl daemon-reload
systemctl enable --now flyhub-engine.service

echo "==> waiting for the engine socket"
for _ in $(seq 20); do
  [[ -S /run/flyhub/engine.sock ]] && break
  sleep 0.25
done

if [[ -S /run/flyhub/engine.sock ]]; then
  echo "engine is up:"
  "$BIN" --engine-status 2>/dev/null || true
  journalctl -u flyhub-engine --no-pager -n 8 || true
else
  echo "the engine did not open its socket; see: journalctl -u flyhub-engine" >&2
  exit 1
fi

echo
echo "Done. Pull a trigger in a game — the trigger motors should follow the grips"
echo "only while the trigger is pressed. Settings live on the Triggers page."
