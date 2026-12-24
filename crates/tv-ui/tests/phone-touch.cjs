// Run from the ignored Rust integration test. The generated PIN arrives on stdin only.
const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const fs = require("node:fs");
(async () => {
    const {pin, previous} = JSON.parse(fs.readFileSync(0, "utf8"));
    const browser = await chromium.launch({channel: "chrome", headless: true});
    try {
        const page = await browser.newPage({viewport:{width:390,height:844}, hasTouch:true, isMobile:true});
        page.setDefaultTimeout(6000);
        page.on("pageerror", error => console.error(error.message));
        page.on("websocket", ws => ws.on("socketerror", error => console.error(error)));
        assert.match(process.argv[2], /^http:\/\/\d+\.\d+\.\d+\.\d+\/pc-tv\/$/);
        await page.route("**/find/**", route => route.abort());
        const response = await page.goto(process.argv[2]);
        const original = {body: await response.text(), headers: response.headers()};
        assert(response.ok());
        for (const digit of pin) await page.locator("#digits button").filter({hasText:digit}).tap();
        await page.locator("#connect").tap();
        await page.locator('[data-panel="touchpad"]').tap();
        await page.waitForFunction(() => stream?.readyState === WebSocket.OPEN && lastSample > 0);
        const canMove = await page.evaluate(() => !!recovery);
        const speed = page.locator("#sensitivity");
        assert.equal(await speed.inputValue(), "100");
        await speed.focus();
        for (let n=0; n<10; n++) await speed.press("ArrowRight");
        assert.equal(await page.locator("#speed").textContent(), "150%");
        await page.reload();
        await page.locator('[data-panel="touchpad"]').tap();
        assert.equal(await speed.inputValue(), "150");
        await page.waitForFunction(() => stream?.readyState === WebSocket.OPEN && lastSample > 0);
        const first = await page.evaluate(() => lastSample);
        await page.waitForFunction(t => lastSample > t, first);
        assert.match(await page.locator("#latency").textContent(), /^<?\d+(\.\d+)? ms$/);
        assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
        if (process.env.PCTV_PAD_PREVIEW) await page.screenshot({path:process.env.PCTV_PAD_PREVIEW});
        const box = await page.locator("#track").boundingBox();
        const cdp = await page.context().newCDPSession(page);
        for (let n = 0; n <= 8; n++) {
            await page.evaluate(() => new Promise(requestAnimationFrame));
            await cdp.send("Input.dispatchTouchEvent", {
                type:n ? "touchMove" : "touchStart",
                touchPoints:[{x:Math.floor(box.x+80)+n*10,y:Math.floor(box.y+150)-n*5}]
            });
        }
        await page.evaluate(() => new Promise(requestAnimationFrame));
        await cdp.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]});
        await page.waitForFunction(() => sentAt.length === 0 && !posting);
        await cdp.detach();
        const samples = await page.evaluate(async () => {
            clearInterval(probeTimer);
            const results = [];
            for (let n=0; n<110; n++) {
                const done = new Promise(resolve => stream.addEventListener("message",resolve,{once:true}));
                const start = performance.now();
                motion.dx += n % 2 ? -1 : 1;
                flush();
                await done;
                if (n>=10) results.push(performance.now()-start);
            }
            return results.sort((a,b) => a-b);
        });
        console.log("100 browser → Slint → browser round trips (ms)", {median:samples[49],p95:samples[94],max:samples[99]});
        assert.equal(await page.evaluate(() => stream.readyState), 1);
        // Force the HTTP fallback through the original query-string decoder.
        await page.evaluate(() => {
            stopPad();
            retryAt = Date.now() + 10000;
            startPad();
        });
        await page.waitForFunction(() => !stream && lastSample > 0);
        assert.match(await page.locator("#latency").textContent(), /^<?\d+(\.\d+)? ms$/);
        assert(await page.evaluate(() => command("/pointer/move?x=12&y=-8")));
        await page.locator('[data-panel="arrows"]').tap();
        await page.locator("#touchpad").waitFor({state:"hidden"});
        assert.equal(await page.locator("#latency").textContent(), "— ms");
        assert.equal(canMove, !!previous);
        if (previous) {
            await page.close();
            await require("./phone-reconnect.cjs")(browser, original, previous, process.argv[2]);
        }
    } finally { await browser.close(); }
})().catch(err => {console.error(err); process.exitCode = 1;});
