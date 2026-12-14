mod view_model;

use std::{thread, time::Duration};
use tv_core::protocol;
use view_model::MemoryView;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let window = MenuWindow::new()?;
    let weak = window.as_weak();
    window.on_close_requested(move || {
        let _ = slint::quit_event_loop();
    });

    // Keep service restarts and slow reads off the window's event loop.
    thread::spawn(move || {
        loop {
            let view = MemoryView::from_sample(protocol::read_memory().ok());
            if weak
                .upgrade_in_event_loop(move |window| {
                    window.set_online(view.online);
                    window.set_above_limit(view.above_limit);
                    window.set_percentage(view.percentage.into());
                    window.set_usage(view.usage);
                    window.set_details(view.details.into());
                })
                .is_err()
            {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
    window.run()
}
