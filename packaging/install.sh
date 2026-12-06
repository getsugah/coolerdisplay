#!/bin/sh
# Installe coolerdisplay comme service systemd. À lancer depuis la racine du dépôt :
#   cargo build --release && sudo packaging/install.sh
set -eu

[ "$(id -u)" -eq 0 ] || { echo "à lancer avec sudo" >&2; exit 1; }
cd "$(dirname "$0")/.."
for b in coolerdisplayd cdctl; do
    [ -x "target/release/$b" ] || { echo "target/release/$b manquant : cargo build --release" >&2; exit 1; }
done

id coolerdisplay >/dev/null 2>&1 || \
    useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin coolerdisplay

install -m 0755 target/release/coolerdisplayd target/release/cdctl /usr/local/bin/
install -m 0644 packaging/71-coolerdisplay.rules /etc/udev/rules.d/
install -m 0644 packaging/coolerdisplay.service /etc/systemd/system/

udevadm control --reload
udevadm trigger --subsystem-match=hidraw --action=change
systemctl daemon-reload
systemctl enable coolerdisplay.service
systemctl restart coolerdisplay.service

echo "coolerdisplay installé ; interface : http://$(hostname -I | awk '{print $1}'):8740/"
