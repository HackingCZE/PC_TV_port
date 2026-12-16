// Run from the ignored Rust integration test. The generated PIN arrives on stdin only.
const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const fs = require("node:fs");
(async () => {
    const pin = fs.readFileSync(0, "utf8").trim();
    const browser = await chromium.launch({channel: "chrome", headless: true});
    try {
        const page = await browser.newPage({viewport:{width:390,height:844}, hasTouch:true, isMobile:true});
        page.setDefaultTimeout(6000);
        page.on("pageerror", error => console.error(error.message));
        page.on("websocket", ws => ws.on("socketerror", error => console.error(error)));
        const response = await page.goto("http://pctv.local/");
        assert(response.ok());
        for (const digit of pin) await page.locator("#digits button").filter({hasText:digit}).tap();
        await page.locator("#connect").tap();
        await page.locator('[data-panel="touchpad"]').tap();
        await page.waitForFunction(() => stream?.readyState === WebSocket.OPEN);
        const box = await page.locator("#track").boundingBox();
        const cdp = await page.context().newCDPSession(page);
        for (let n = 0; n <= 8; n++) {
            await cdp.send("Input.dispatchTouchEvent", {
                type:n ? "touchMove" : "touchStart",
                touchPoints:[{x:Math.floor(box.x+80)+n*10,y:Math.floor(box.y+150)-n*5}]
            });
        }
        await cdp.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]});
        await page.waitForFunction(() => inFlight === 0 && !posting);
        const samples = await page.evaluate(async () => {
            const results = [];
            for (let n=0; n<110; n++) {
                const done = new Promise(resolve => stream.addEventListener("message",resolve,{once:true}));
                const start = performance.now();
                dx += n % 2 ? -1 : 1;
                flush();
                await done;
                if (n>=10) results.push(performance.now()-start);
            }
            return results.sort((a,b) => a-b);
        });
        console.log("100 browser → Slint → browser round trips (ms)", {median:samples[49],p95:samples[94],max:samples[99]});
        assert.equal(await page.evaluate(() => stream.readyState), 1);
        // Force the HTTP fallback through the original query-string decoder.
        assert(await page.evaluate(() => {
            stopPad();
            return command("/pointer/move?x=12&y=-8");
        }));
    } finally { await browser.close(); }
})().catch(err => {console.error(err); process.exitCode = 1;});
