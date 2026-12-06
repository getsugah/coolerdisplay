#!/bin/sh
# Installation depuis les sources (sans paquet), dans /usr/local. À lancer depuis la racine du dépôt :
#   cargo build --release && sudo packaging/install.sh
# Préférer les paquets .deb / .rpm quand c'est possible.
set -eu

[ "$(id -u)" -eq 0 ] || { echo "à lancer avec sudo" >&2; exit 1; }
cd "$(dirname "$0")/.."
for b in coolerdisplayd cdctl; do
    [ -x "target/release/$b" ] || { echo "target/release/$b manquant : cargo build --release" >&2; exit 1; }
done

install -m 0755 target/release/coolerdisplayd target/release/cdctl /usr/local/bin/
install -D -m 0644 packaging/coolerdisplay.sysusers /etc/sysusers.d/coolerdisplay.conf
install -m 0644 packaging/70-coolerdisplay.rules /etc/udev/rules.d/
sed 's#/usr/bin/coolerdisplayd#/usr/local/bin/coolerdisplayd#' packaging/coolerdisplay.service \
    > /etc/systemd/system/coolerdisplay.service
chmod 0644 /etc/systemd/system/coolerdisplay.service

systemd-sysusers coolerdisplay.conf
udevadm control --reload
udevadm trigger --subsystem-match=hidraw --action=change
systemctl daemon-reload
systemctl enable coolerdisplay.service
systemctl restart coolerdisplay.service

echo "coolerdisplay installé ; interface : http://$(hostname -I | awk '{print $1}'):8740/"
