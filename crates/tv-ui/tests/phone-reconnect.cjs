// Only the new TV address can reach the real test relay. Simulate all other devices.
const assert = require("node:assert/strict");

module.exports = async function reconnect(browser, original, previous, next) {
    const page = await browser.newPage({hasTouch:true, isMobile:true});
    const {old} = previous;
    const {id,ticket,proofs} = JSON.parse(previous.credentials);
    const network = new URL(old).hostname.split(".").slice(0,3).join(".") + ".";
    const host = Number(new URL(next).hostname.split(".")[3]);
    let down = false, interrupt = true, resumed = false, wrong = false;
    const errors = [];
    await page.context().addCookies([old, next].map(url => ({name:"test",value:"private",url})));
    await page.route("**/*", async route => {
        const req = route.request();
        const url = req.url();
        const headers = await req.allHeaders();
        const reply = (body, extra={}) => route.fulfill({status:200, body, headers:extra});
        if (url === old) {
            return reply(original.body, {"content-type":"text/html; charset=utf-8",
                "content-security-policy":original.headers["content-security-policy"].replace(new URL(next).host, new URL(old).host)});
        }
        if (url === old+"status") {
            if (down && interrupt) {
                interrupt = false;
                down = false;
                return route.abort();
            }
            return down ? route.abort() : reply("ask");
        }
        if (url === old+"recovery") return reply(JSON.stringify({id,ticket,proofs}));
        if (url === next+"resume") {
            resumed = headers["x-pc-tv"] === ticket && req.method() === "POST";
            return route.continue();
        }
        if (url === next || url === next+"recovery" || url === next+"status") return route.continue();
        if (url.endsWith("/find/"+id)) {
            if (headers.cookie || headers.referer || headers["x-pc-tv"] || req.method() !== "GET" ||
                headers.origin !== new URL(old).origin || !url.startsWith("http://"+network)) errors.push("unsafe probe");
            const cors = {"access-control-allow-origin":new URL(old).origin};
            // A different device gives a real proof for the wrong IP.
            // The old lease is synthetic. Deliver the actual relay response through
            // the same Playwright route so both addresses share a network context.
            if (url.startsWith(next)) {
                const response = await page.context().request.get(url, {
                    headers: {Origin: headers.origin, Cookie: ""}, maxRedirects:0
                });
                if (response.status() !== 200 || response.headers()["access-control-allow-origin"] !== headers.origin) {
                    errors.push("invalid discovery response");
                }
                return route.fulfill({response});
            }
            if (!wrong) {
                wrong = true;
                return reply(proofs.slice((host-1)*32,host*32),cors);
            }
            return route.abort();
        }
        errors.push("unexpected request");
        return route.abort();
    });
    await page.goto(old);
    await page.waitForFunction(() => !!recovery, undefined, {timeout:3000});
    await page.locator('[data-panel="keyboard"]').tap();
    await page.evaluate(() => { sensitivity.value = 165; sensitivity.oninput(); });
    down = true;
    await page.evaluate(() => checkConnection());
    await page.waitForFunction(() => !finding, undefined, {timeout:4000});
    assert.equal(page.url(), old);
    assert(!wrong && !resumed && !interrupt);
    down = true;
    await page.evaluate(() => checkConnection());
    await page.waitForURL(url => url.origin === new URL(next).origin, {timeout:8200});
    await page.locator("#keyboard").waitFor({state:"visible",timeout:4000});
    assert.equal(page.url(), next);
    assert.equal(await page.locator("#sensitivity").inputValue(), "165");
    assert(wrong && resumed);
    assert(await page.evaluate(() => !!recovery && post("/status")));
    assert.deepEqual(errors, []);
    await page.close();
    console.log("Paired tab moved to the verified IP without a PIN or cookies in discovery");
};
