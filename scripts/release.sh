#!/usr/bin/env bash
# Prepare a release and, after a typed confirmation, publish it:
#   bash scripts/release.sh 0.2.5
# Sets the version, starts the notes in docs/releases, runs the tests and builds
# the update package and the ISO with their checksums into target. Until the
# confirmation nothing is committed, tagged or sent. A run that stopped can be
# repeated. The pushed tag makes GitHub build the same files again and publish
# them, see .github/workflows/build.yml.
set -euo pipefail
cd "$(dirname "$0")/.."
fail() { echo "$1" >&2; exit 1; }
version=${1:-}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$ ]] || {
    echo 'Usage: bash scripts/release.sh 0.2.5' >&2
    exit 2
}
if ! command -v cargo >/dev/null && [[ -f "$HOME/.cargo/env" ]]; then
    source "$HOME/.cargo/env"
fi
tag="v$version"
notes="docs/releases/$version.md"
branch=$(git symbolic-ref --quiet --short HEAD) || fail 'Check out a branch first.'
head=$(git rev-parse HEAD)
case $branch in
main | release/*) ;;
*) fail "Releases come from main or release/*, not from $branch." ;;
esac
other=$(git status --porcelain --untracked-files=all -- . ":!Cargo.toml" ":!Cargo.lock" ":!$notes")
[[ -z "$other" ]] || fail "Commit or put away these files first:"$'\n'"$other"
# Without an answer from GitHub this stops, and does not take the tag for free.
taken=$(git ls-remote --tags origin "refs/tags/$tag")
[[ -z "$taken" ]] && ! git rev-parse --quiet --verify "refs/tags/$tag" >/dev/null || fail "$tag exists already."

# The four packages share the workspace's version. Cargo.lock repeats it.
python3 - "$version" <<'X'
import pathlib, re, sys
new = sys.argv[1]
def order(version):
    core, _, test = version.partition("-")
    parts = [(0, int(p), "") if p.isdigit() else (1, 0, p) for p in test.split(".")]
    return [int(n) for n in core.split(".")], not test, parts
toml, lock = pathlib.Path("Cargo.toml"), pathlib.Path("Cargo.lock")
text = toml.read_text()
old = re.search(r'^\[workspace\.package\]\nversion = "([^"]+)"', text, re.M)
if order(new) < order(old[1]):
    sys.exit(f"{new} is older than {old[1]}, and a TV never goes back.")
toml.write_text(text[: old.start(1)] + new + text[old.end(1) :])
lock.write_text(re.sub(r'(name = "tv-\w+"\nversion = ")[^"]+', rf"\g<1>{new}", lock.read_text()))
X

extra=$(git diff --no-color HEAD -- Cargo.toml Cargo.lock | grep '^[-+]' | grep -vE '^(---|\+\+\+) |^[-+]version = "' || true)
[[ -z "$extra" ]] || fail "Commit or put away the other changes in Cargo.toml and Cargo.lock first:"$'\n'"$extra"

if [[ ! -f "$notes" ]]; then
    last=$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null || true)
    {
        printf 'TODO: one sentence about this version.\n\n**New since %s**\n' "${last#v}"
        git log --reverse --no-merges --format='- %s.' ${last:+"$last..HEAD"}
        printf '\n**Update**\n- Settings → System → Updates.\n\n**Known problems**\n- TODO\n'
    } > "$notes"
fi
# The TV shows the first list, each item up to its first full stop.
! grep -q TODO "$notes" || fail "Finish $notes, then run this again."

cargo test --workspace --locked
bash scripts/package.sh
# Never the image of the test bench, which can erase a disk without asking.
PC_TV_BENCH=0 bash scripts/build-iso.sh
iso="pc-tv-$version.iso"
mv target/pc-tv.iso "target/$iso"
(cd target && sha256sum "$iso" | tee "$iso.sha256")

git --no-pager diff --stat HEAD
cat <<X

Built in target: pc-tv-$version-amd64.tar.gz, $iso and their checksums.
Try them before you go on.

Next, this commits the version and its notes on $branch, tags the commit
$tag and pushes both to $(git remote get-url origin).
GitHub then publishes the release, and TVs offer it to their users.
That cannot be taken back.
X
[[ -t 0 ]] || fail 'Nothing was committed or sent. Run this in a terminal to confirm.'
read -rp "Type $tag to publish it, or anything else to stop: " answer
[[ "$answer" == "$tag" ]] || fail 'Nothing was committed or sent.'
# The question may have waited for hours while the image was tried.
[[ "$(git symbolic-ref --quiet --short HEAD)" == "$branch" && "$(git rev-parse HEAD)" == "$head" ]] ||
    fail "$branch is not what was built any more. Nothing was committed or sent."
files=(Cargo.toml Cargo.lock "$notes")
git add "${files[@]}"
git diff --cached --quiet -- "${files[@]}" || git commit -m "Release $version" -- "${files[@]}"
git tag -a "$tag" -m "Release $version"
git push --atomic origin "$branch" "refs/tags/$tag" || {
    # Left here, the tag would stop the next run.
    git tag -d "$tag" >/dev/null
    fail "GitHub did not take it, and $tag is removed here again. Bring $branch up to date and run this again."
}
echo "Pushed. Follow it at https://github.com/HackingCZE/PC_TV_port/actions"
