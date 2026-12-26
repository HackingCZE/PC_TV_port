// node crates/tv-ui/tests/youtube-restart.cjs
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const source = fs.readFileSync(path.join(__dirname, "../src/chrome/youtube.js"), "utf8");

function page(address) {
    const video = { mediaKeys: {}, readyState: 0 };
    const page = { video, id: "a", calls: [], tick: undefined };
    const player = {
        getVideoData: () => ({ video_id: page.id }),
        stopVideo: () => page.calls.push("stop"),
        playVideo: () => page.calls.push("play"),
    };
    vm.runInNewContext(source, {
        location: new URL(address),
        console: { warn() {} },
        document: { querySelector: what => (what === "video" ? video : player) },
        setInterval: run => { page.tick = run; },
    });
    page.seconds = n => { for (let i = 0; i < n; i++) page.tick(); };
    return page;
}

const tv = "https://www.youtube.com/tv#/watch?v=a";
assert.equal(page("https://www.youtube.com/watch?v=a").tick, undefined, "only the television page");

let p = page(tv);
p.seconds(5);
assert.deepEqual(p.calls, [], "a slow start is left alone");
p.seconds(1);
assert.deepEqual(p.calls, ["stop", "play"], "a black video starts again");
p.seconds(100);
assert.equal(p.calls.length, 12, "it gives up after six tries");
p.id = "b";
p.seconds(6);
assert.equal(p.calls.length, 14, "another video gets its own tries");

p = page(tv);
p.video.readyState = 1;
p.seconds(60);
p.video.readyState = 0;
p.video.mediaKeys = null;
p.seconds(60);
assert.deepEqual(p.calls, [], "a video that has data or no encryption is left alone");
console.log("ok");
