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
    Subtitle,
}

pub enum Update {
    #[cfg(test)]
    AudioRate(f64),
    Time(f64, f64),
    End,
    Error(String),
}

pub struct Playback {
    pub frames: Receiver<Frame>,
    pub updates: Receiver<Update>,
    pub commands: Sender<Control>,
}

pub fn start(path: PathBuf, size: (u32, u32), volume: i32) -> Playback {
    // At most one frame can wait for the UI, even if the display stalls.
    let (render, frames) = mpsc::sync_channel(1);
    let (send, updates) = mpsc::channel();
    let (commands, receive) = mpsc::channel();
    thread::spawn(move || {
        let result = Player::new()
            .and_then(|mut player| player.play(&path, size, volume, receive, render, &send));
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
                (c"ytdl", c"no"),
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

    fn control(&self, cmd: Control) -> Result<(), String> {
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
            Control::Subtitle => self.command(&[c"cycle", c"sub"]),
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
        self.control(Control::Volume(volume))?;
        self.command(&[c"loadfile", &file, c"replace"])?;
        let mut sample = Instant::now();
        loop {
            match commands.try_recv() {
                Ok(command) => {
                    let _ = self.control(command);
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
                let _ = frames.try_send(self.render(size)?);
            }
            if sample.elapsed() >= Duration::from_millis(200) {
                #[cfg(test)]
                let _ = updates.send(Update::AudioRate(
                    self.number(c"audio-out-params/samplerate"),
                ));
                let _ = updates.send(Update::Time(
                    self.number(c"time-pos"),
                    self.number(c"duration"),
                ));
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
