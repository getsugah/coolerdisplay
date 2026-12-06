if [ "$1" -eq 0 ]; then
    systemctl disable --now coolerdisplay.service || :
fi
