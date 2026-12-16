#!/usr/bin/env bash
# Run the timing tests inside the VirtualBox test machine once per core count
# and print one block of results per count.
#
# Run from Git Bash on Windows: bash scripts/bench-vm.sh [core counts]
# Needs VBoxManage, PuTTY's plink and pscp, and the WSL build setup of dev.sh.
# The machine's host key must be cached by PuTTY, or its fingerprint given in
# PC_TV_HOSTKEY (plink prints it when it refuses to connect).
#
# Each round swaps the guest's ~/.xinitrc for one that runs the tests on the
# real screen after boot and then puts the normal session back.
set -euo pipefail
cd "$(dirname "$0")/.."

vm="${PC_TV_VM:-pc-tv}"
vbox="${VBOXMANAGE:-VBoxManage}"
putty="${PUTTY_DIR:-/c/Program Files/PuTTY}"
login=(-batch -P 2222 -pw pctv)
[[ -z ${PC_TV_HOSTKEY:-} ]] || login+=(-hostkey "$PC_TV_HOSTKEY")
cores=("$@")
[[ ${#cores[@]} -gt 0 ]] || cores=(1 2 4 6)
work=target/bench
mkdir -p "$work"

guest() { "$putty/plink" -ssh "${login[@]}" tv@127.0.0.1 "$1" </dev/null; }
state() { "$vbox" showvminfo "$vm" --machinereadable | sed -n 's/^VMState="\(.*\)"\r\?$/\1/p'; }
# wait_for <seconds> <command...>: retry every 3 seconds until it succeeds.
wait_for() {
    local left=$1
    shift
    until "$@" >/dev/null 2>&1; do
        ((left -= 3, left > 0)) || return 1
        sleep 3
    done
}
is_off() { [[ $(state) == poweroff ]]; }
power_off() {
    is_off && return
    "$vbox" controlvm "$vm" acpipowerbutton
    wait_for 60 is_off || "$vbox" controlvm "$vm" poweroff
    wait_for 30 is_off
}
power_on() {
    "$vbox" startvm "$vm" --type gui >/dev/null
    wait_for 180 guest true
}

# The test binary is built where the app is built, then copied out of WSL.
wsl.exe -d Ubuntu --cd "$(pwd -W)" -- bash -lc "
    set -e
    export CARGO_TARGET_DIR=\${CARGO_TARGET_DIR:-\$HOME/.cache/pc-tv-port/target}
    cargo test --release --locked -p tv-ui --bin tv-ui --no-run --message-format=json \
        | sed -n 's/.*\"executable\":\"\([^\"]*tv_ui-[^\"]*\)\".*/\1/p' | tail -1 \
        | xargs -I{} cp {} $work/tv-ui-test"

cat > "$work/xinitrc" <<'GUEST'
#!/bin/sh
# Temporary ~/.xinitrc written by scripts/bench-vm.sh.
# Put the normal session back first, so a failure here cannot repeat.
mv "$HOME/.xinitrc.pctv" "$HOME/.xinitrc"
# Screen size, window manager and Chrome preload as in the real session,
# without its last line, which starts the menu.
sed '$d' /opt/pctv/session.sh > /tmp/prepare.sh
. /tmp/prepare.sh
# Let the boot and the Chrome preload finish before measuring.
sleep 30
cd "$HOME/bench"
# The local video test needs more than twelve seconds, the test clip has ten.
mkdir -p media/Videos
[ -e media/Videos/long1080.mp4 ] || ! command -v ffmpeg >/dev/null ||
    ffmpeg -v error -stream_loop 2 -i "$HOME/Videos/bbb1080.mp4" -c copy media/Videos/long1080.mp4
export PC_TV_TEST_SIZE="${RES:-1920x1080}" PC_TV_MEDIA_ROOT="$HOME/bench/media"
# The tests do not pick a renderer. A virtual machine gets the software one,
# as select_renderer in main.rs chooses for it.
export SLINT_BACKEND="${SLINT_BACKEND:-winit-software}"
ticks() { awk '/^cpu /{print $2+$3+$4+$7+$8, $2+$3+$4+$5+$6+$7+$8}' /proc/stat; }
# run <label> <test>: one test with its results and the processor load.
run() {
    echo "-- $1"
    before=$(ticks)
    timeout 240 ./tv-ui-test --ignored --nocapture "$2" 2>&1 |
        grep -o -e '[0-9]* UI ticks.*' -e '10 s of playback.*' -e 'Chrome [wf].*' -e 'Chrome picture.*' -e '.*panicked.*' ||
        echo "no result"
    echo "$before $(ticks)" |
        awk '{printf "CPU busy %.0f%% of all cores\n", 100*($3-$1)/($4-$2)}'
}
# The video pages are served from here. The YouTube page reports through
# requests that the server logs.
python3 -m http.server 8000 --bind 127.0.0.1 --directory "$HOME" 2> served.log &
{
    echo "== $(nproc) cores"
    run "menu, moving focus" measure_pointer_response
    run "local video, libmpv" measure_video_playback
    run "Chrome, canvas animation" measure_chrome_playback
    for clip in bbb1080.mp4 bbb1080.webm; do
        [ -e "$HOME/Videos/$clip" ] || continue
        PC_TV_TEST_PAGE="http://127.0.0.1:8000/bench/clip.html?$clip" \
            run "Chrome, local $clip" measure_chrome_playback
    done
    PC_TV_TEST_PAGE="http://127.0.0.1:8000/bench/youtube.html?$(cat youtube-id)" \
        run "Chrome, YouTube" measure_chrome_playback
    # One line per ten seconds on the video's own timeline.
    sed -n 's/.*GET \/youtube?\([^ ]*\).*/YouTube \1/p' served.log | tr '&' ' '
} > result.txt 2>&1
touch done
GUEST

# Both pages go fullscreen on the F key, as the Chrome test expects.
cat > "$work/clip.html" <<'PAGE'
<!doctype html><style>*{margin:0;background:black}video{width:100vw;height:100vh;display:block}</style>
<video muted autoplay loop></video>
<script>
document.querySelector("video").src = "/Videos/" + location.search.slice(1);
onkeydown = e => { if (e.key === "f") document.documentElement.requestFullscreen(); };
</script>
PAGE
cat > "$work/youtube.html" <<'PAGE'
<!doctype html><style>*{margin:0;background:black}iframe{width:100vw;height:100vh;display:block;border:0}</style>
<div id="player"></div>
<script src="https://www.youtube.com/iframe_api"></script>
<script>
onkeydown = e => { if (e.key === "f") document.documentElement.requestFullscreen(); };
function onYouTubeIframeAPIReady() {
    const player = new YT.Player("player", {
        videoId: location.search.slice(1),
        playerVars: { autoplay: 1, mute: 1, controls: 0, vq: "hd1080" },
        events: {
            onReady: () => { player.playVideo(); watch(player); },
            // The player picks a quality by itself. This undocumented call
            // holds it at 1080p where the video offers it.
            onStateChange: () => player.setPlaybackQualityRange?.("hd1080", "hd1080"),
        },
    });
}
// Report how long each ten seconds of the timeline took and at which quality.
function watch(player) {
    let from = null, since = 0;
    setInterval(() => {
        const at = player.getCurrentTime();
        if (player.getPlayerState() !== 1) return;
        if (from === null) { from = at; since = performance.now(); return; }
        if (at - from < 10) return;
        const took = ((performance.now() - since) / 1000).toFixed(1);
        fetch(`/youtube?timeline=${(at - from).toFixed(1)}s&took=${took}s&quality=${player.getPlaybackQuality()}`);
        from = null;
    }, 100);
}
</script>
PAGE
# Big Buck Bunny at 60 frames per second, offered up to 4K.
echo "${PC_TV_YOUTUBE:-aqz-KE-bpKQ}" > "$work/youtube-id"

for n in "${cores[@]}"; do
    is_off && { power_on || { echo "$vm did not start" >&2; exit 1; }; }
    guest 'mkdir -p ~/bench && rm -f ~/bench/done ~/bench/result.txt'
    "$putty/pscp" "${login[@]}" -q "$work"/{tv-ui-test,xinitrc,clip.html,youtube.html,youtube-id} \
        tv@127.0.0.1:bench/
    # YouTube sends VP9. A local VP9 copy of the test clip separates the cost
    # of the codec from the cost of the network.
    guest '[ -e ~/Videos/bbb1080.webm ] || ! command -v ffmpeg >/dev/null ||
           ffmpeg -v error -t 30 -i ~/Videos/bbb1080.mp4 -c:v libvpx-vp9 -deadline realtime \
               -cpu-used 8 -b:v 4M -an ~/Videos/bbb1080.webm' || true
    guest 'chmod +x ~/bench/tv-ui-test && [ -e ~/.xinitrc.pctv ] || mv ~/.xinitrc ~/.xinitrc.pctv
           tr -d "\r" < ~/bench/xinitrc > ~/.xinitrc && sync'
    power_off
    # The session lock outlives the power-off by a moment.
    wait_for 30 "$vbox" modifyvm "$vm" --cpus "$n"
    power_on || { echo "$vm did not start with $n cores" >&2; exit 1; }
    wait_for 1200 guest 'test -e ~/bench/done' || echo "no result with $n cores" >&2
    guest 'cat ~/bench/result.txt' | tee -a "$work/results.txt"
done
echo "Results: $work/results.txt. The machine is left running with ${cores[-1]} cores."
