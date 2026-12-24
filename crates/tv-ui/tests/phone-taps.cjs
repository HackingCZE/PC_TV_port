// node crates/tv-ui/tests/phone-taps.cjs
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const source = fs.readFileSync(path.join(__dirname, "../src/remote/taps.js"), "utf8");

function page() {
    const page = { now: 1000, slept: 0, timers: new Map(), statuses: 0 };
    let id = 0;
    const context = vm.createContext({
        performance: { now: () => page.now },
        Date: { now: () => 1e12 + page.now + page.slept },
        setTimeout: (run, ms, value) => {
            page.timers.set(++id, { at: page.now + ms, run: () => run(value) });
            return id;
        },
        clearTimeout: id => page.timers.delete(id),
        showStatus: () => page.statuses++,
    });
    vm.runInContext(source.replace("TAP_LIMIT", "500"), context);
    page.run = code => vm.runInContext(code, context);
    page.wait = ms => {
        page.now += ms;
        for (const [id, timer] of page.timers) {
            if (timer.at <= page.now) { page.timers.delete(id); timer.run(); }
        }
    };
    // An answer from a TV whose clock is `ahead`, after a trip there and back.
    page.answer = (ahead, there, back) => {
        const sent = page.now, day = page.run("started()");
        page.wait(there);
        const time = page.now + ahead;
        page.wait(back);
        page.run(`syncClock(${time}, ${sent}, ${day})`);
    };
    // How old the TV finds a tap made now that takes `queued` and `network`.
    page.age = (ahead, queued, network) => {
        page.run("tap = newTap()");
        page.wait(queued);
        const made = page.run("stamp(tap)");
        page.wait(network);
        page.run("tap.answered()");
        return (page.now + ahead - made) | 0; // Wraps, as the TV does it.
    };
    return page;
}

// The age holds the wait on the phone and in the network, less the way there of the
// trip that taught the clock. So it is never too much.
let p = page();
assert.equal(p.run("stamp(newTap())"), 0, "without an answer the moment is not known");
p.answer(70000, 10, 10);
assert.equal(p.age(70000, 200, 900), 1090);
p.answer(70000, 1500, 5);
assert.equal(p.age(70000, 0, 30), 20, "a slow answer does not spoil the clock");
p.answer(70000, 4, 0);
assert.equal(p.age(70000, 0, 30), 26);
p.answer(-500, 10, 10);
assert.equal(p.age(-500, 100, 10), 100, "the TV restarted");
const ahead = 2 ** 32 - 30 - p.now;
p.answer(ahead, 0, 0);
assert.equal(p.age(ahead, 40, 10), 50);
assert.equal(p.run("stamp(tap)"), 2 ** 32 - 30, "made before the TV's clock wraps");
assert.equal(p.run("stamp(newTap())"), 20, "and after");
p.run("syncClock(0, 0, 0)");
assert(p.run("clock"), "an answer without a time changes nothing");
assert(!p.run("clockAged()"));
p.wait(60001);
assert(p.run("clockAged()"));

// Slow Wi-Fi does not make every tap look old, whichever way is the slow one.
for (const [there, back] of [[600, 600], [0, 1200], [1200, 0]]) {
    p = page();
    p.answer(70000, there, back);
    assert(p.age(70000, 0, there) <= 0, `${there} there and ${back} back`);
    p.wait(15001);
    assert(p.run("clockAged()"), "a quicker answer is wanted soon");
    p.answer(70000, 10, 10);
    assert.equal(p.age(70000, 0, 700), 690, "and a tap that got stuck shows again");
}

// A phone that slept unnoticed does not trust its clock, nor carry out a tap from before.
p = page();
assert(p.run("clockAged()"), "nothing learned yet");
p.answer(70000, 10, 10);
p.run("a = newTap()");
p.slept = 3600000;
assert.equal(p.run("stamp(newTap())"), 0);
assert(p.run("clockAged() && tooOld(a) && !tooOld(newTap())"));
p.answer(70000 + p.slept, 10, 400);
assert.equal(p.age(70000 + p.slept, 40, 30), 60);
p.run("a.answered()");

// The page says that it waits only while a tap has had no answer for a while.
p = page();
p.run("a = newTap(); b = newTap()");
p.wait(249);
assert.equal(p.run("late"), 0);
p.wait(1);
assert.equal(p.run("late"), 2);
p.run("a.answered(); a.answered()");
assert.equal(p.run("late"), 1);
p.run("b.answered(); c = newTap(); c.answered()");
p.wait(300);
assert.equal(p.run("late"), 0);
assert.equal(p.statuses, 4);

// Moves merge, clicks stay apart and in their place.
const sent = () => {
    const all = [];
    for (let next; (next = p.run("nextInput()"));) {
        all.push(next.tap ? "click" : `${next.kind ? "scroll" : "move"} ${next.x} ${next.y}`);
    }
    return all.join(", ");
};
p.run("motion.dx += 3; motion.dx += 4; addClick(); addClick(); motion.dy += 5; motion.scroll += 60");
assert.equal(sent(), "move 7 0, click, click, move 0 5, scroll 0 60");
p.run("motion.dx = 3; addClick(); motion.dx = 4");
p.wait(501);
p.run("addClick()");
assert.equal(sent(), "move 7 0, click", "a stuck click goes, its moves stay");
p.run("motion.dx = 3; addClick(); clearPad()");
assert.equal(sent(), "");
p.run("motion.dx = 40000");
assert.equal(sent(), "move 32767 0, move 7233 0");
console.log("ok");
