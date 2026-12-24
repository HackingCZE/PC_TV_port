//! One worker owns libmpv, including its software render context. Only owned
//! pixel buffers and small messages cross the boundary to the Slint thread.
use libmpv2_sys as mpv;
use slint::{Rgb8Pixel, SharedPixelBuffer};
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

pub type Frame = SharedPixelBuffer<Rgb8Pixel>;

pub enum Control {
    Pause(bool),
    Seek(i32),
    SeekTo(f64),
    Volume(i32),
    /// Asks for `Update::Subtitles`.
    Subtitles,
    /// Shows a track by its number, or none.
    Subtitle(Option<i64>),
}

/// A subtitle track, from the file or from one beside it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: i64,
    pub title: String,
    /// Such as `cs` or `cze`, often empty.
    pub language: String,
    pub shown: bool,
}

pub enum Update {
    #[cfg(test)]
    AudioRate(f64),
    /// Frames per second of the source, picture height, the frames that the
    /// decoder and the output dropped so far, and the time spent in `render`.
    #[cfg(test)]
    Stats(f64, f64, f64, Duration),
    Time(f64, f64),
    Subtitles(Vec<Track>),
    End,
    Error(String),
}

/// The source's frames per second and the frames dropped so far, for the
/// timing test that plays in the window.
#[cfg(test)]
pub static STATS: std::sync::Mutex<(f64, f64)> = std::sync::Mutex::new((0., 0.));

pub struct Playback {
    pub frames: Receiver<Frame>,
    pub updates: Receiver<Update>,
    pub commands: Sender<Control>,
}

pub fn start(path: PathBuf, size: (u32, u32), volume: i32) -> Playback {
    start_at(path, size, volume, 0.)
}

/// Starts `from` seconds into the video.
pub fn start_at(path: PathBuf, size: (u32, u32), volume: i32, from: f64) -> Playback {
    // At most one frame can wait for the UI, even if the display stalls.
    let (render, frames) = mpsc::sync_channel(1);
    let (send, updates) = mpsc::channel();
    let (commands, receive) = mpsc::channel();
    thread::spawn(move || {
        let result = Player::new().and_then(|mut player| {
            if from > 0. {
                let from = CString::new(format!("{from:.1}")).unwrap();
                player.command(&[c"set", c"start", &from])?;
            }
            player.play(&path, size, volume, receive, render, &send)
        });
        let _ = send.send(match result {
            Ok(()) => Update::End,
            Err(e) => Update::Error(e),
        });
    });
    Playback {
        frames,
        updates,
        commands,
    }
}

/// The render node of the graphics chip that a screen is connected to, from
/// /sys/class/drm. libva takes the first chip on its own. In a laptop with two
/// that can be one that cannot decode, such as a Radeon R5 M330. The sound plays
/// without a picture, and the driver hangs in the kernel. Then PC TV cannot end
/// and a restart of the session leaves a black screen until the next boot.
fn decoder(drm: &Path) -> Option<CString> {
    let connector = std::fs::read_dir(drm).ok()?.flatten().find(|entry| {
        std::fs::read_to_string(entry.path().join("status"))
            .is_ok_and(|status| status.trim() == "connected")
    })?;
    // The connector's device is the card, and the card's device the chip.
    let nodes = std::fs::read_dir(connector.path().join("device/device/drm")).ok()?;
    let node = nodes
        .flatten()
        .filter_map(|node| node.file_name().into_string().ok())
        .find(|name| name.starts_with("renderD"))?;
    CString::new(format!("/dev/dri/{node}")).ok()
}

/// The subtitle tracks from mpv's `track-list`, whose properties `text` reads.
fn tracks(text: impl Fn(&str) -> String) -> Vec<Track> {
    let count = text("track-list/count").parse().unwrap_or(0);
    let of = |index: i32, name: &str| text(&format!("track-list/{index}/{name}"));
    (0..count)
        .filter(|&index| of(index, "type") == "sub")
        .filter_map(|index| {
            Some(Track {
                id: of(index, "id").parse().ok()?,
                title: of(index, "title"),
                language: of(index, "lang"),
                shown: of(index, "selected") == "yes",
            })
        })
        .collect()
}

struct Player {
    handle: *mut mpv::mpv_handle,
    renderer: *mut mpv::mpv_render_context,
}

fn check(code: i32) -> Result<(), String> {
    if code < 0 {
        Err(mpv::mpv_error_str(code).to_owned())
    } else {
        Ok(())
    }
}

impl Player {
    fn new() -> Result<Self, String> {
        // SAFETY: this worker alone owns both handles. No callbacks or pointers
        // outlive the synchronous calls. Drop releases the renderer first.
        unsafe {
            let handle = mpv::mpv_create();
            if handle.is_null() {
                return Err("libmpv".into());
            }
            let mut player = Self {
                handle,
                renderer: null_mut(),
            };
            for (key, value) in [
                (c"vo", c"libmpv"),
                (c"config", c"no"),
                (c"load-scripts", c"no"),
                // Web addresses are resolved by yt-dlp. H.264 decodes with the
                // least processor time and most graphics chips decode it.
                (c"ytdl", c"yes"),
                (
                    c"ytdl-format",
                    c"bestvideo[height<=1080][vcodec^=avc1]+bestaudio/best[height<=1080]/best",
                ),
                (c"osc", c"no"),
                (c"osd-level", c"0"),
                (c"sub-auto", c"fuzzy"),
            ] {
                check(mpv::mpv_set_option_string(
                    handle,
                    key.as_ptr(),
                    value.as_ptr(),
                ))?;
            }
            // Decode on the graphics chip where one can, on the processor
            // otherwise. PC_TV_HWDEC=no turns it off for a driver that misbehaves.
            let hwdec = std::env::var("PC_TV_HWDEC").unwrap_or_else(|_| "auto-copy".into());
            let hwdec = CString::new(hwdec).map_err(|e| e.to_string())?;
            check(mpv::mpv_set_option_string(
                handle,
                c"hwdec".as_ptr(),
                hwdec.as_ptr(),
            ))?;
            if let Some(device) = decoder(Path::new("/sys/class/drm")) {
                check(mpv::mpv_set_option_string(
                    handle,
                    c"vaapi-device".as_ptr(),
                    device.as_ptr(),
                ))?;
            }
            if std::env::var("PULSE_SERVER").as_deref() == Ok("unix:/mnt/wslg/PulseServer") {
                check(mpv::mpv_set_option_string(
                    handle,
                    c"ao".as_ptr(),
                    c"pulse".as_ptr(),
                ))?;
            }
            check(mpv::mpv_initialize(handle))?;
            let mut params = [
                mpv::mpv_render_param {
                    type_: mpv::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                    data: c"sw".as_ptr().cast_mut().cast(),
                },
                mpv::mpv_render_param {
                    type_: 0,
                    data: null_mut(),
                },
            ];
            check(mpv::mpv_render_context_create(
                &mut player.renderer,
                handle,
                params.as_mut_ptr(),
            ))?;
            Ok(player)
        }
    }

    fn command(&self, args: &[&CStr]) -> Result<(), String> {
        let mut argv: Vec<_> = args.iter().map(|arg| arg.as_ptr()).collect();
        argv.push(null());
        // SAFETY: the array is null terminated and the strings remain borrowed.
        check(unsafe { mpv::mpv_command(self.handle, argv.as_mut_ptr()) })
    }

    fn number(&self, name: &CStr) -> f64 {
        let mut value = 0.0_f64;
        // SAFETY: MPV_FORMAT_DOUBLE writes one f64, unavailable before load.
        unsafe {
            mpv::mpv_get_property(
                self.handle,
                name.as_ptr(),
                mpv::mpv_format_MPV_FORMAT_DOUBLE,
                std::ptr::from_mut(&mut value).cast(),
            );
        }
        value
    }

    fn text(&self, name: &str) -> String {
        let name = CString::new(name).unwrap();
        // SAFETY: mpv returns null or a string that is ours until mpv_free.
        unsafe {
            let value = mpv::mpv_get_property_string(self.handle, name.as_ptr());
            if value.is_null() {
                return String::new();
            }
            let text = CStr::from_ptr(value).to_string_lossy().into_owned();
            mpv::mpv_free(value.cast());
            text
        }
    }

    fn control(&self, cmd: Control, updates: &Sender<Update>) -> Result<(), String> {
        match cmd {
            Control::Pause(pause) => {
                self.command(&[c"set", c"pause", if pause { c"yes" } else { c"no" }])
            }
            Control::Seek(step) => self.command(&[
                c"seek",
                &CString::new(step.to_string()).unwrap(),
                c"relative+exact",
            ]),
            Control::SeekTo(seconds) => self.command(&[
                c"seek",
                &CString::new(seconds.to_string()).unwrap(),
                c"absolute+exact",
            ]),
            Control::Volume(v) => {
                self.command(&[c"set", c"volume", &CString::new(v.to_string()).unwrap()])
            }
            Control::Subtitles => {
                let _ = updates.send(Update::Subtitles(tracks(|name| self.text(name))));
                Ok(())
            }
            Control::Subtitle(track) => {
                let track = track.map_or_else(|| "no".into(), |id| id.to_string());
                self.command(&[c"set", c"sid", &CString::new(track).unwrap()])
            }
        }
    }

    fn render(&self, (width, height): (u32, u32)) -> Result<Frame, String> {
        let mut pixels = Frame::new(width, height);
        let mut dimensions = [width as i32, height as i32];
        let mut stride = width as usize * 3;
        let mut params = [
            mpv::mpv_render_param {
                type_: mpv::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                data: dimensions.as_mut_ptr().cast(),
            },
            mpv::mpv_render_param {
                type_: mpv::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                data: c"rgb24".as_ptr().cast_mut().cast(),
            },
            mpv::mpv_render_param {
                type_: mpv::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                data: std::ptr::from_mut(&mut stride).cast(),
            },
            mpv::mpv_render_param {
                type_: mpv::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                data: pixels.make_mut_bytes().as_mut_ptr().cast(),
            },
            mpv::mpv_render_param {
                type_: 0,
                data: null_mut(),
            },
        ];
        // SAFETY: rgb24 uses three tightly packed bytes per pixel, matching
        // Rgb8Pixel. All parameter storage lives through this synchronous render.
        check(unsafe { mpv::mpv_render_context_render(self.renderer, params.as_mut_ptr()) })?;
        Ok(pixels)
    }

    fn play(
        &mut self,
        path: &Path,
        size: (u32, u32),
        volume: i32,
        commands: Receiver<Control>,
        frames: SyncSender<Frame>,
        updates: &Sender<Update>,
    ) -> Result<(), String> {
        let file = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        self.control(Control::Volume(volume), updates)?;
        self.command(&[c"loadfile", &file, c"replace"])?;
        let mut sample = Instant::now();
        let mut shown = (-1., -1.);
        #[cfg(test)]
        let mut rendering = Duration::ZERO;
        loop {
            match commands.try_recv() {
                Ok(command) => {
                    let _ = self.control(command, updates);
                }
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                Err(mpsc::TryRecvError::Empty) => {}
            }
            // SAFETY: consume event data before the next mpv_wait_event call.
            let event = unsafe { &*mpv::mpv_wait_event(self.handle, 0.008) };
            if event.event_id == mpv::mpv_event_id_MPV_EVENT_END_FILE {
                if !event.data.is_null() {
                    let end = unsafe { &*event.data.cast::<mpv::mpv_event_end_file>() };
                    check(end.error)?;
                }
                return Ok(());
            }
            // SAFETY: renderer is valid for this worker's entire lifetime.
            let flags = unsafe { mpv::mpv_render_context_update(self.renderer) };
            if flags & u64::from(mpv::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0 {
                #[cfg(test)]
                let began = Instant::now();
                let _ = frames.try_send(self.render(size)?);
                #[cfg(test)]
                {
                    rendering += began.elapsed();
                }
            }
            if sample.elapsed() >= Duration::from_millis(200) {
                #[cfg(test)]
                let _ = updates.send(Update::AudioRate(
                    self.number(c"audio-out-params/samplerate"),
                ));
                #[cfg(test)]
                let _ = updates.send(Update::Stats(
                    self.number(c"container-fps"),
                    self.number(c"height"),
                    self.number(c"decoder-frame-drop-count") + self.number(c"frame-drop-count"),
                    rendering,
                ));
                // Nobody reads the times of a video paused in the background.
                let time = (self.number(c"time-pos"), self.number(c"duration"));
                if time != shown {
                    shown = time;
                    let _ = updates.send(Update::Time(time.0, time.1));
                }
                sample = Instant::now();
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: the context was created for this handle and must be released first.
        unsafe {
            if !self.renderer.is_null() {
                mpv::mpv_render_context_free(self.renderer);
            }
            mpv::mpv_terminate_destroy(self.handle);
        }
    }
}

/// A laptop as the kernel shows it: a Radeon first, without a screen, and the
/// Intel chip with the panel.
#[test]
fn the_chip_with_the_screen_decodes() {
    let dir = tempfile::tempdir().unwrap();
    let drm = dir.path().join("class");
    assert_eq!(decoder(&drm), None);
    for (card, node, connector, status) in [
        ("card0", "renderD128", "card0-VGA-1", "disconnected\n"),
        ("card1", "renderD129", "card1-eDP-1", "connected\n"),
    ] {
        let chip = dir.path().join(format!("chip-{card}"));
        std::fs::create_dir_all(chip.join("drm").join(node)).unwrap();
        std::fs::create_dir_all(chip.join("drm").join(card)).unwrap();
        std::fs::create_dir_all(drm.join(card)).unwrap();
        std::os::unix::fs::symlink(&chip, drm.join(card).join("device")).unwrap();
        std::fs::create_dir_all(drm.join(connector)).unwrap();
        std::fs::write(drm.join(connector).join("status"), status).unwrap();
        std::os::unix::fs::symlink(drm.join(card), drm.join(connector).join("device")).unwrap();
    }
    assert_eq!(decoder(&drm).unwrap().as_c_str(), c"/dev/dri/renderD129");
}

#[test]
fn subtitle_tracks_from_mpv() {
    let list = [
        ("count", "3"),
        ("0/type", "video"),
        ("0/id", "1"),
        ("1/type", "sub"),
        ("1/id", "1"),
        ("1/lang", "cze"),
        ("1/selected", "yes"),
        ("2/type", "sub"),
        ("2/id", "2"),
        ("2/title", "film.en.srt"),
        ("2/selected", "no"),
    ];
    let text = |name: &str| {
        let name = name.strip_prefix("track-list/").unwrap();
        let entry = list.iter().find(|(key, _)| *key == name);
        entry.map_or_else(String::new, |(_, value)| (*value).into())
    };
    let track = |id, title: &str, language: &str, shown| Track {
        id,
        title: title.into(),
        language: language.into(),
        shown,
    };
    let (first, second) = (
        track(1, "", "cze", true),
        track(2, "film.en.srt", "", false),
    );
    assert_eq!(tracks(text), [first, second]);
    assert_eq!(tracks(|_| String::new()), []);
}

#[test]
#[ignore = "Needs PC_TV_TEST_VIDEO, a local test clip with audio"]
fn decodes_in_process() {
    let path = PathBuf::from(std::env::var_os("PC_TV_TEST_VIDEO").unwrap());
    let player = start(path, (640, 360), 0);
    let image = player
        .frames
        .recv_timeout(Duration::from_secs(8))
        .unwrap_or_else(|_| {
            panic!(
                "No decoded frame: {:?}",
                player
                    .updates
                    .try_iter()
                    .find_map(|msg| if let Update::Error(e) = msg {
                        Some(e)
                    } else {
                        None
                    })
            )
        });
    assert!(image.as_bytes().iter().any(|&v| v > 100));
    player.commands.send(Control::Pause(true)).unwrap();
    player.commands.send(Control::Seek(1)).unwrap();
    player.commands.send(Control::Pause(false)).unwrap();
    let mut time_advanced = false;
    let mut audio_rate = 0.;
    loop {
        match player.updates.recv_timeout(Duration::from_secs(6)).unwrap() {
            Update::AudioRate(rate) => {
                if rate > 0. {
                    audio_rate = rate
                }
            }
            Update::Stats(..) | Update::Subtitles(_) => {}
            Update::Time(pos, len) => {
                time_advanced |= pos > 1.0 && len > 1.0;
            }
            Update::End => break,
            Update::Error(e) => panic!("{e}"),
        }
    }
    assert!(time_advanced);
    assert!(audio_rate > 0., "No decoded audio output");
    println!("Audio output {audio_rate} Hz");
}

#[test]
#[ignore = "Needs PC_TV_TEST_VIDEO, a file or a web address. Measures ten seconds of its timeline"]
fn measure_stream() {
    let source = PathBuf::from(std::env::var_os("PC_TV_TEST_VIDEO").unwrap());
    let begin = Instant::now();
    // PC_TV_TEST_SIZE=1280x720 renders a smaller picture than the default.
    let size = std::env::var("PC_TV_TEST_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    let size = size.unwrap_or((1920, 1080));
    let player = start(source, size, 0);
    let mut frames = 0;
    let (mut rate, mut height, mut dropped, mut rendering) = (0., 0., 0., Duration::ZERO);
    // Wall clock, position, frames, drops and render time when the measured part began.
    let mut from = None;
    loop {
        if player.frames.recv_timeout(Duration::from_millis(5)).is_ok() {
            if frames == 0 {
                println!("First picture after {:.1} s", begin.elapsed().as_secs_f32());
            }
            frames += 1;
        }
        for update in player.updates.try_iter() {
            match update {
                Update::Stats(r, h, d, t) => (rate, height, dropped, rendering) = (r, h, d, t),
                // Skip the first two seconds, where the player still catches up.
                Update::Time(pos, _) if from.is_none() && pos >= 2. => {
                    from = Some((Instant::now(), pos, frames, dropped, rendering));
                }
                Update::Time(pos, _) => {
                    let Some((since, start, shown, lost, spent)) = from else {
                        continue;
                    };
                    if pos - start < 10. {
                        continue;
                    }
                    let took = since.elapsed().as_secs_f32();
                    println!(
                        "{:.1} s of a {height:.0}p source at {rate:.0} frames per second took {took:.1} s: \
                         {:.0} frames per second shown at {size:?}, {:.0} frames dropped, \
                         {:.1} ms per frame in render",
                        pos - start,
                        (frames - shown) as f32 / took,
                        dropped - lost,
                        (rendering - spent).as_secs_f32() * 1000. / (frames - shown).max(1) as f32
                    );
                    return;
                }
                Update::End => panic!("The video ended before ten seconds"),
                Update::Error(e) => panic!("{e}"),
                Update::AudioRate(_) | Update::Subtitles(_) => {}
            }
        }
        assert!(begin.elapsed() < Duration::from_secs(120), "No playback");
    }
}
