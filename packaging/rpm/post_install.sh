systemd-sysusers coolerdisplay.conf || :
systemctl daemon-reload || :
udevadm control --reload || :
udevadm trigger --subsystem-match=hidraw --action=change || :
udevadm settle --timeout=10 || :
if [ "$1" -eq 1 ]; then
    systemctl preset coolerdisplay.service || :
    echo "coolerdisplay installé. Pour démarrer le service : systemctl enable --now coolerdisplay"
    echo "Interface web ensuite sur http://<adresse-de-la-machine>:8740/ (ouvrir le port 8740/tcp dans firewalld si besoin)"
else
    systemctl try-restart coolerdisplay.service || :
fi
