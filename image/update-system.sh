#!/bin/bash
# Brings the part of PC TV that belongs to root to the published version $1.
# The session user may run this as root without a password, so it decides
# nothing but the version: the files come from GitHub into a folder of root,
# and never go back to an older version.
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
version=${1:-}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$ ]] || {
    echo 'Usage: update-system.sh 0.2.2' >&2
    exit 2
}
# dpkg takes 0.3.0~rc.1 for older than 0.3.0, as the version means it.
present=$(cat /opt/pctv/system-version 2>/dev/null || echo 0)
dpkg --compare-versions "$(tr - '~' <<< "$version")" ge "$(tr - '~' <<< "$present")" || {
    echo "The system part is at $present already" >&2
    exit 0
}
url="https://github.com/HackingCZE/PC_TV_port/releases/download/v$version"
file="pc-tv-$version-amd64.tar.gz"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
wget -q --tries=3 --timeout=30 "$url/$file" "$url/$file.sha256"
sha256sum --check --status "$file.sha256"
tar -xzf "$file" --no-same-owner system
bash system/system.sh "$version"
