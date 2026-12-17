# Intro logo videos

`animation.html` is the animation itself: open it in a browser to play it with each sound variant.
The videos in `crates/tv-ui/intro/` are rendered from it frame by frame, so they are exact and sharp.

Needs Python 3, Node 22+, Google Chrome and ffmpeg (libx264, aac).
`render.mjs` starts Chrome from `C:/Program Files/Google/Chrome/Application/chrome.exe`;
set `CHROME=/path/to/chrome` elsewhere.

## Render the frames

Run from the project root. The height argument picks the size: `2160` gives 3840x2160, `1080` (default) 1920x1080.
Both give the same picture; 4K just has twice the pixels.

```sh
python tools/intro/make_page.py 2160      # writes tools/intro/page.html (generated, ~1.7 MB, do not commit)
node tools/intro/render.mjs target/intro 123457 1729 40213 77551 90817
```

This writes `target/intro/sound.wav` and `target/intro/seed-<n>/f0000.png`…`f0185.png`
(3.1 s at 60 fps). At 4K that takes about 2.5 minutes and 80 MB.
Each seed is one splash. The seeds above are in the order of `intro-1.mp4`…`intro-5.mp4`.

## Encode

From `target/intro`. Render at 4K. The 1080p files are downscaled from the 4K frames with lanczos,
which gives cleaner edges than a direct 1080p render: the liquid filter leaves the badge edge without
anti-aliasing, and the downscale smooths it.
The colours are converted with BT.709 and tagged as such, which is what mpv assumes for HD video,
so the mint stays `#7CDAB3`.

```sh
n=0
for seed in 123457 1729 40213 77551 90817; do
  n=$((n + 1))
  for out in "intro-$n-4k.mp4:scale=out_color_matrix=bt709:out_range=tv" \
             "intro-$n.mp4:scale=1920:1080:flags=lanczos:out_color_matrix=bt709:out_range=tv"; do
    ffmpeg -y -framerate 60 -i "seed-$seed/f%04d.png" -i sound.wav \
      -vf "${out#*:},setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv" \
      -c:v libx264 -profile:v high -preset slow -crf 16 -pix_fmt yuv420p \
      -c:a aac -b:a 128k -ar 48000 -af "loudnorm=I=-20:TP=-3,afade=t=out:st=2.8:d=0.3" \
      -shortest -movflags +faststart "${out%%:*}"
  done
done
```

Frames rendered at 1080p: keep only the first `out` line and name its file `intro-$n.mp4`.

The app plays every `.mp4` in its intro folder, picked at random, so put only one set (1080p or 4K) there.

Sound credits: [CREDITS.md](CREDITS.md).
