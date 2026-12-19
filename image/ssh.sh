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

# Only the TV user, and only from private networks. Debian reads this folder
# before its own settings, and the first value of PermitRootLogin counts.
restrict() {
    mkdir -p /etc/ssh/sshd_config.d &&
    cat > /etc/ssh/sshd_config.d/00-pctv.conf <<'X'
# Written by /opt/pctv/ssh.sh.
AllowUsers tv@10.0.0.0/8 tv@172.16.0.0/12 tv@192.168.0.0/16
PermitRootLogin no
X
}

# The shell ignores -e in a tested function, so && joins the steps.
# Installing starts the server, so the restriction comes first.
enable_ssh() {
    restrict &&
    if [ ! -x /usr/sbin/sshd ]; then
        export DEBIAN_FRONTEND=noninteractive
        # One unreachable source must not stop an installation from the others.
        apt-get update >&2 || true
        apt-get install -y --no-install-recommends -o DPkg::Lock::Timeout=60 openssh-server >&2
    fi &&
    systemctl enable --now ssh.service >&2
}

disable_ssh() {
    for unit in ssh.socket ssh.service; do
        if systemctl cat "$unit" >/dev/null 2>&1; then
            systemctl disable --now "$unit" >&2
        fi
    done
}

case "$1" in
    enable)
        # A server that did not start stays enabled and would come up after a
        # restart while the switch shows off.
        if [ "$password" = changed ] && ! enable_ssh; then
            disable_ssh
            exit 1
        fi
        ;;
    disable) disable_ssh ;;
    status) ;;
    *) exit 2 ;;
esac
if systemctl is-active --quiet ssh.service ssh.socket; then
    echo "on $password"
else
    echo "off $password"
fi
