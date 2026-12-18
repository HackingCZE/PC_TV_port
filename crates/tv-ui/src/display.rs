//! Screens and their modes as xrandr lists them. Nothing here runs xrandr.

/// One rate of a resolution. The rate is kept as xrandr printed it, because
/// `xrandr --rate` takes it back.
#[derive(Clone)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub rate: String,
    pub current: bool,
    pub preferred: bool,
}

pub struct Output {
    pub name: String,
    pub modes: Vec<Mode>,
}

/// Connected outputs from `xrandr --query` run with `LC_ALL=C`. Interlaced
/// modes and modes with other names, such as one added with `--newmode`, are
/// left out.
pub fn parse(text: &str) -> Vec<Output> {
    let mut outputs = Vec::new();
    let mut connected = false;
    for line in text.lines() {
        // `*` marks the current rate and `+` the preferred one, which follows
        // a space when the rate is not current: "30.00 +".
        let line = line.replace(" +", "+");
        let mut words = line.split_whitespace();
        if !line.starts_with(char::is_whitespace) {
            let name = words.next().unwrap_or_default().to_owned();
            connected = words.next() == Some("connected");
            if connected {
                outputs.push(Output {
                    name,
                    modes: Vec::new(),
                });
            }
            continue;
        }
        let Some(output) = outputs.last_mut().filter(|_| connected) else {
            continue;
        };
        let Some((width, height)) = words
            .next()
            .and_then(|name| name.split_once('x'))
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        else {
            continue;
        };
        output.modes.extend(words.map(|word| Mode {
            width,
            height,
            rate: word.trim_end_matches(['*', '+']).into(),
            current: word.contains('*'),
            preferred: word.contains('+'),
        }));
    }
    outputs
}

#[cfg(test)]
mod tests {
    use super::*;

    // The session added `pctv` because the driver does not list 1920x1080.
    const VIRTUALBOX: &str = "\
Virtual-1 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 0mm x 0mm
   800x600       60.00 +
   1920x1440     60.00
   1024x768      60.00
   pctv          59.96*
Virtual-2 disconnected (normal left inverted right x axis y axis)
Virtual-3 disconnected (normal left inverted right x axis y axis)
Virtual-4 disconnected (normal left inverted right x axis y axis)
Virtual-5 disconnected (normal left inverted right x axis y axis)
Virtual-6 disconnected (normal left inverted right x axis y axis)
Virtual-7 disconnected (normal left inverted right x axis y axis)
Virtual-8 disconnected (normal left inverted right x axis y axis)
";

    const WSLG: &str = "\
XWAYLAND0 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 340mm x 190mm
   1920x1080     59.96*+
   1280x720      59.86
";

    // A 4K TV on HDMI 1.4, which prefers 30 Hz and was left at 50 Hz.
    const TV_AT_30: &str = "\
HDMI-2 connected 1920x1080+0+0 (normal left inverted right x axis y axis) 1210mm x 680mm
   3840x2160     30.00 +  25.00    24.00
   1920x1080     50.00*   60.00    59.94
   1920x1080i    60.00    50.00    59.94
   1920x1080_60.00  59.96
";

    #[test]
    fn display_marks_and_skipped_modes() {
        let tv = parse(TV_AT_30);
        let modes = &tv[0].modes;
        assert_eq!(modes.len(), 6);
        assert!(modes[0].preferred && !modes[0].current && !modes[1].preferred);
        assert!(modes[3].current && !modes[3].preferred && modes[3].rate == "50.00");
        let wslg = parse(WSLG);
        assert!(wslg[0].modes[0].current && wslg[0].modes[0].preferred);
    }

    #[test]
    fn display_virtual_machine_and_no_screen() {
        let vm = parse(VIRTUALBOX);
        assert_eq!((vm.len(), vm[0].modes.len()), (1, 3));
        assert!(!vm[0].modes.iter().any(|m| m.current));
        assert!(parse("DP-1 disconnected (normal left)\n   1920x1080     60.00*").is_empty());
    }
}
