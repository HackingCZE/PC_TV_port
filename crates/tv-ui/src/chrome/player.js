// Isolated world. Report playback activity and fullscreen control visibility.
(() => {
    if (globalThis.pcTvPlayer || typeof globalThis.pcTvControls !== "function") return;
    globalThis.pcTvPlayer = true;
    // timeupdate stops on pause or buffering. A short lease also expires on tab close.
    let lastPlaying = -Infinity;
    document.addEventListener("timeupdate", event => {
        const media = event.target;
        if (media instanceof HTMLMediaElement && !media.paused && !media.ended &&
            performance.now() - lastPlaying > 700) {
            lastPlaying = performance.now();
            globalThis.pcTvControls("playing");
        }
    }, true);
    const controls = [
        ".ytp-chrome-bottom", ".jw-controlbar", ".plyr__controls", ".vjs-control-bar",
        ".mejs__controls", ".shaka-controls-button-panel", ".fp-controls",
        "[role=toolbar]", "[class*=control-bar]", "[class*=player-controls]"
    ].join(",");
    let timer, pending, hidden = false, activity = performance.now(), heartbeat = 0;
    function report(hide) {
        const now = performance.now();
        if (hidden === hide && (!hide || now - heartbeat < 800)) return;
        globalThis.pcTvControls(hide ? "hidden" : "visible");
        // A ring around a button that is not shown would float over the video.
        globalThis.pcTvRing?.(hide);
        hidden = hide;
        heartbeat = now;
    }
    function visible(el) {
        const r = el.getBoundingClientRect();
        return r.width > 0 && r.height > 0 && r.top < innerHeight && r.bottom > 0 &&
            !el.closest('[aria-hidden="true"]') &&
            el.checkVisibility({visibilityProperty: true, opacityProperty: true});
    }
    function update() {
        const root = document.fullscreenElement || document;
        const video = root instanceof HTMLVideoElement ? root :
            Array.from(root.querySelectorAll("video")).find(v => {
                const r = v.getBoundingClientRect();
                return r.width >= innerWidth * .5 && r.height >= innerHeight * .5 && visible(v);
            });
        if (!video) return report(false);
        const bars = root.querySelectorAll(controls);
        if (bars.length) return report(!Array.from(bars).some(visible));
        // Chrome's built-in controls live in closed shadow DOM. Use the player's
        // cursor and input activity when a site exposes no control bar.
        report(!video.paused && !video.ended &&
            (getComputedStyle(video).cursor === "none" || performance.now() - activity > 3000));
    }
    function watch() {
        clearInterval(timer);
        timer = undefined;
        if (document.hidden || (!document.fullscreenElement &&
            (innerWidth < screen.width - 2 || innerHeight < screen.height - 2))) {
            return report(false);
        }
        activity = performance.now();
        update();
        timer = setInterval(update, 200);
    }
    for (const event of ["pointermove", "pointerdown", "keydown"]) {
        window.addEventListener(event, () => {
            if (!timer) return;
            activity = performance.now();
            // Check after the page handles the input. A key that leaves
            // the controls hidden should not flash the clock.
            if (hidden && !pending) pending = requestAnimationFrame(() => {
                pending = undefined;
                if (timer) update();
            });
        }, {capture: true, passive: true});
    }
    for (const event of ["fullscreenchange", "resize", "visibilitychange", "pageshow"]) {
        window.addEventListener(event, watch, true);
    }
    window.addEventListener("pagehide", () => { clearInterval(timer); report(false); });
    watch();
})();
