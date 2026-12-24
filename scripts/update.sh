#!/usr/bin/env bash
# Download a published PC TV release and let the next TV session start it.
# Settings → Updates runs this script. By hand: bash scripts/update.sh v0.2.0
# Prints the percentage downloaded, a number on each line. When anything is
# wrong with the release, the version in use stays.
set -euo pipefail
tag=${1:-}
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$ ]] || {
    echo 'Usage: bash scripts/update.sh v0.2.0' >&2
    exit 2
}
url="${PC_TV_RELEASES:-https://github.com/HackingCZE/PC_TV_port/releases/download}/$tag"
file="pc-tv-${tag#v}-amd64.tar.gz"
base="${XDG_DATA_HOME:-$HOME/.local/share}/pc-tv-port"
mkdir -p "$base/releases"
work=$(mktemp -d "$base/releases/$tag.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
cd "$work"
LC_ALL=C wget --progress=dot:mega --tries=3 --timeout=30 -O "$file" "$url/$file" 2>&1 |
    sed -un 's/.* \([0-9]\{1,3\}\)%.*/\1/p'
wget -q --tries=3 --timeout=30 -O "$file.sha256" "$url/$file.sha256"
sha256sum --check --status "$file.sha256" || { echo "$file differs from its checksum" >&2; exit 1; }
tar -xzf "$file" tv-ui tv-service
# A version this system cannot run, such as one that needs a library the image
# does not have, must not replace the one that works.
[[ "$(timeout 20 ./tv-ui --version)" == "${tag#v}" ]] || { echo "$tag does not run here" >&2; exit 1; }
# The part that belongs to root comes first, so that the new version finds its
# packages. Systems from before 0.2.2 have no script for it, see updates.rs.
system=/opt/pctv/update-system.sh
if [[ -z "${PC_TV_RELEASES:-}" && -x "$system" ]]; then
    sudo -n "$system" "${tag#v}" >&2 || { echo "The system part of $tag failed" >&2; exit 1; }
fi
rm "$file" "$file.sha256"
ln -s "$work" "$work/current"
old=$(readlink -f "$base/current" || true)
# image/session.sh counts the starts of the new version in this file until it has
# run for a while, and goes back to the version named last if it does not. A
# version still on trial itself is no way back, the one before it is.
back=${old##*/}
[[ -x "$old/tv-ui" ]] || back=
if [[ -f "$base/trial" ]] && read -r trial _ before < "$base/trial" && [[ "$trial" == "$back" ]]; then
    back=$before
fi
# The link can reach the disk before the files it names. A power cut in between
# would leave empty programs in use, and an empty trial to undo them.
sync -f "$work"
echo "${work##*/} 0 $back" > "$base/trial"
sync "$base/trial"
rm -f "$base/failed"
mv -Tf "$work/current" "$base/current"
trap - EXIT
# The version in use until now and the one to go back to stay, the others go.
find "$base/releases" -mindepth 1 -maxdepth 1 ! -path "$work" ! -path "$old" ! -path "$base/releases/$back" -exec rm -rf {} +
echo "$tag is ready. Restart the TV session to use it." >&2
