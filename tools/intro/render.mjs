// Renders page.html frame by frame in headless Chrome and writes PNG frames
// plus the sound, one folder per seed. Usage: node render.mjs <out dir> <seed>...
// The frame size is the one page.html was made for (make_page.py's height argument).
import { spawn } from 'node:child_process';
import { mkdirSync, writeFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const [outDir, ...seeds] = process.argv.slice(2);
const FPS = 60, PORT = 9339;
const chrome = spawn(process.env.CHROME ?? 'C:/Program Files/Google/Chrome/Application/chrome.exe', [
  '--headless=new', `--remote-debugging-port=${PORT}`, `--user-data-dir=${mkdtempSync(join(tmpdir(), 'intro-'))}`,
  '--hide-scrollbars', '--force-device-scale-factor=1', 'about:blank'], { stdio: 'ignore' });

const sleep = ms => new Promise(r => setTimeout(r, ms));
let target;
for (let i = 0; i < 50 && !target; i++) {
  await sleep(200);
  try { target = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find(t => t.type === 'page'); } catch {}
}
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise(r => ws.onopen = r);
let id = 0; const pending = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); if (pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } };
const cdp = (method, params = {}) => new Promise((res, rej) => {
  const n = ++id; pending.set(n, m => m.error ? rej(new Error(JSON.stringify(m.error))) : res(m.result));
  ws.send(JSON.stringify({ id: n, method, params }));
});
const run = async expr => {
  const r = await cdp('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails));
  return r.result.value;
};

try {
  await cdp('Page.navigate', { url: pathToFileURL(join(import.meta.dirname, 'page.html')).href });
  for (let i = 0; i < 100 && !(await run('window.ready === true').catch(() => false)); i++) await sleep(100);
  const duration = await run('window.duration'), [width, height] = await run('window.size');
  await cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, 'sound.wav'), Buffer.from(await run('renderSound()'), 'base64'));
  for (const seed of seeds) {
    const dir = join(outDir, `seed-${seed}`);
    mkdirSync(dir, { recursive: true });
    await run(`prepare(${seed})`);
    const frames = Math.round(duration * FPS);
    for (let f = 0; f < frames; f++) {
      await run(`drawAt(${f / FPS})`);
      const shot = await cdp('Page.captureScreenshot', { format: 'png', clip: { x: 0, y: 0, width, height, scale: 1 } });
      writeFileSync(join(dir, `f${String(f).padStart(4, '0')}.png`), Buffer.from(shot.data, 'base64'));
    }
    console.log(`seed ${seed}: ${frames} frames`);
  }
} finally {
  ws.close(); chrome.kill();
}
