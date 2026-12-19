// Runs in the page's own world, on YouTube's television page only. Its player
// sometimes never asks for the first picture or sound of an encrypted video,
// most often after an advertisement. The screen then stays black for good.
// Starting the video again gets past it, though not always at the first try.
(() => {
    if (location.hostname !== "www.youtube.com" || !location.pathname.startsWith("/tv") ||
        globalThis.pcTvRestart) return;
    globalThis.pcTvRestart = true;
    // A slow start took 3.3 seconds in the tests, so a shorter wait would cut it off.
    const WAIT = 5, TRIES = 6;
    let black = 0, tries = 0, last;
    setInterval(() => {
        const video = document.querySelector("video");
        const player = document.querySelector(".html5-video-player");
        const id = player?.getVideoData?.()?.video_id;
        if (id !== last || video?.readyState > 0) tries = 0;
        if (id !== last || !video?.mediaKeys || video.readyState > 0) black = 0;
        else black += 1;
        last = id;
        if (black < WAIT || tries === TRIES) return;
        black = 0;
        tries += 1;
        console.warn(`PC TV starts a black video again, try ${tries}`);
        player.stopVideo();
        player.playVideo();
    }, 1000);
})();
