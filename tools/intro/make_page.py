# Turns the browser preview (animation.html) into page.html, a page that draws
# one exact frame on request, and renders the "Brana" sound offline.
# Usage, from any folder: python make_page.py [height]
# height 1080 (default) gives 1920x1080, 2160 gives 3840x2160: the same picture, twice the pixels.
import base64, os, re, sys
HERE = os.path.dirname(os.path.abspath(__file__))
H = int(sys.argv[1]) if len(sys.argv) > 1 else 1080
W = H * 16 // 9
src = open(os.path.join(HERE, 'animation.html'), encoding='utf-8').read()
script = src[src.index('<script>') + 8:src.index('</script>')]
vis = script[:script.index('// Sound: CC0 recordings')]
snd = script[script.index('// Sound: CC0 recordings'):script.index('const box = document.getElementById')]

def rep(text, old, new):
    assert old in text, old[:60]
    return text.replace(old, new)

# the 900x300 drawing scaled 2.2x at 1080p, centred
S = 2.2 * (H / 1080)
OX, OY = W / 2 - 450 * S, H / 2 - 150 * S
vis = rep(vis, "seed(Date.now() | 0);", "seed(window.SEED);")
vis = rep(vis, "  if (start === null) { requestAnimationFrame(frame); return; }\n", "")
vis = rep(vis, "  const speed = document.getElementById('slow').checked ? .25 : 1;\n", "")
vis = rep(vis, "  const t = Math.min((now - start) / 1000 * speed, FADE), fade = 1;",
          "  const t = now / 1000, fade = 1 - span(t, FADE, END);")
vis = rep(vis, "  L.clearRect(0, 0, W, H); T.clearRect(0, 0, W, H);",
          f"  for (const c of [L, T]) {{ c.setTransform(1, 0, 0, 1, 0, 0); c.clearRect(0, 0, {W}, {H}); c.setTransform({S}, 0, 0, {S}, {OX}, {OY}); }}")
vis = rep(vis, "  requestAnimationFrame(frame);\n}", "}")
# No cross-fade at the end: the liquid itself morphs into the badge. Every drop
# ends fully inside the badge, the badge grows to its exact size, and the blur
# that makes the drops look liquid runs down to zero, so the outline sharpens
# into the exact rounded rectangle of the logo.
vis = rep(vis, "  // \"TV\" cut into slanted strips",
          "  parts.forEach(p => p.rEnd = Math.min(p.r * 2.2, p.tx - bx, bx + BW - p.tx, p.ty - (CY - BH / 2), CY + BH / 2 - p.ty) - 2);\n  // \"TV\" cut into slanted strips")
vis = rep(vis, "p.r * (1 + gi * 1.2));", "p.r + (p.rEnd - p.r) * gi);")
vis = rep(vis, "L.globalAlpha = fade * g; rrect(", "L.globalAlpha = fade; rrect(")
vis = rep(vis, "  T.globalAlpha = fade * span(t, JOINED - .25, JOINED); T.fillStyle = MINT; rrect(T, bx, CY - BH / 2, BW, BH, 26);\n",
          f"  document.getElementById('blur').setAttribute('stdDeviation', {6 * S} * (1 - ease(span(t, JOINED - .45, JOINED))));\n")
vis = rep(vis, "const BURST = 0.5, GATHER = 1.2, JOINED = 2.2, FADE = 3.0, END = 3.4;",
          "const BURST = 0.5, GATHER = 1.2, JOINED = 2.2, FADE = 2.8, END = 3.1;")

snd = rep(snd, "AC = new AudioContext();", "AC = new OfflineAudioContext(2, Math.round(48000 * END), 48000);")
brana = re.search(r"\['Brána'.*?\]\]\],", snd, re.S).group(0)

font = base64.b64encode(open(os.path.join(HERE, '../../crates/tv-ui/ui/fonts/Inter.ttf'), 'rb').read()).decode()
page = f'''<!doctype html><meta charset="utf-8">
<style>
@font-face{{font-family:Inter;src:url(data:font/ttf;base64,{font})}}
body{{margin:0;background:#000;overflow:hidden}}
canvas{{position:absolute;left:0;top:0}}
#liquid{{filter:url(#goo)}}
</style>
<svg width="0" height="0"><filter id="goo"><feGaussianBlur id="blur" stdDeviation="{6 * S}"/><feColorMatrix values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 22 -9"/></filter></svg>
<canvas id="liquid" width="{W}" height="{H}"></canvas><canvas id="text" width="{W}" height="{H}"></canvas>
<script type="module">
await document.fonts.load('800 84px Inter');
{vis}
{snd}
const BRANA = {brana[brana.index('['):-1]};
window.prepare = seed => {{ window.SEED = seed; setup(); }};
window.drawAt = t => frame(t * 1000);
window.duration = END;
window.size = [{W}, {H}];
// The sound of variant 4, rendered faster than real time, returned as 16-bit WAV in base64.
window.renderSound = async () => {{
  await load();
  OUT.gain.value = .6;
  BRANA[2].forEach(l => layer(0, l));
  const b = await AC.startRendering(), n = b.length, out = new DataView(new ArrayBuffer(44 + n * 4));
  const str = (o, s) => [...s].forEach((c, i) => out.setUint8(o + i, c.charCodeAt(0)));
  str(0, 'RIFF'); out.setUint32(4, 36 + n * 4, true); str(8, 'WAVEfmt '); out.setUint32(16, 16, true);
  out.setUint16(20, 1, true); out.setUint16(22, 2, true); out.setUint32(24, 48000, true); out.setUint32(28, 192000, true);
  out.setUint16(32, 4, true); out.setUint16(34, 16, true); str(36, 'data'); out.setUint32(40, n * 4, true);
  for (let i = 0; i < n; i++) for (let c = 0; c < 2; c++)
    out.setInt16(44 + i * 4 + c * 2, Math.max(-1, Math.min(1, b.getChannelData(c)[i])) * 32767, true);
  let bin = ''; const u = new Uint8Array(out.buffer);
  for (let i = 0; i < u.length; i += 32768) bin += String.fromCharCode(...u.subarray(i, i + 32768));
  return btoa(bin);
}};
window.ready = true;
</script>
'''
open(os.path.join(HERE, 'page.html'), 'w', encoding='utf-8').write(page)
print('page', len(page) // 1024, 'KB')
