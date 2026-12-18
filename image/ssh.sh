#!/bin/sh
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
cd /

# A fixed login and a fixed password. Never pass the hash in argv or print it.
password=default
if getent shadow tv | perl -F: -ane '
    next unless $F[0] eq "tv" && $F[1] =~ /^\$/;
    my $check = crypt("pctv", $F[1]);
    $changed = defined($check) && $check =~ /^\$/ && $check ne $F[1];
    END { exit !$changed }
'; then
    password=changed
fi

case "$1" in
    enable)
        if [ "$password" = changed ]; then
            if [ ! -x /usr/sbin/sshd ]; then
                export DEBIAN_FRONTEND=noninteractive
                apt-get update >&2
                apt-get install -y --no-install-recommends openssh-server >&2
            fi
            systemctl enable --now ssh.service >&2
        fi
        ;;
    disable)
        for unit in ssh.socket ssh.service; do
            if systemctl cat "$unit" >/dev/null 2>&1; then
                systemctl disable --now "$unit" >&2
            fi
        done
        ;;
    status) ;;
    *) exit 2 ;;
esac
if systemctl is-active --quiet ssh.service ssh.socket; then
    echo "on $password"
else
    echo "off $password"
fi
