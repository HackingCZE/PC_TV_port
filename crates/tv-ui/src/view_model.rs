use tv_core::memory::Memory;
use tv_core::protocol::{App, LaunchResult};

pub fn app_name(app: App) -> &'static str {
    match app {
        App::Chrome => "Google Chrome",
        App::Video => "Video",
        App::Photos => "Fotky",
        App::Files => "Soubory",
    }
}

pub fn launch_message(app: App, result: std::io::Result<LaunchResult>) -> String {
    let name = app_name(app);
    match result {
        Ok(LaunchResult::Started) => format!("{name} · Zpět do menu přes Alt + Tab"),
        Ok(LaunchResult::Unavailable) => format!("{name} · Aplikace není nainstalovaná"),
        Ok(LaunchResult::Failed) => format!("{name} · Spuštění se nezdařilo"),
        Err(_) => "Služba neodpovídá. Zkus to znovu.".into(),
    }
}

pub struct MemoryView {
    pub online: bool,
    pub above_limit: bool,
    pub percentage: String,
    pub usage: f32,
    pub details: String,
}

impl MemoryView {
    pub fn from_sample(sample: Option<Memory>) -> Self {
        let Some(memory) = sample else {
            return Self {
                online: false,
                above_limit: false,
                percentage: "—".into(),
                usage: 0.0,
                details: "Čekám na službu tv-service…".into(),
            };
        };
        let gib = |kib: u64| kib as f64 / 1_048_576.0;
        Self {
            online: true,
            above_limit: memory.above_limit(),
            percentage: format!("{:.1} %", memory.used_percent()).replace('.', ","),
            usage: (memory.used_percent() / 100.0) as f32,
            details: format!(
                "Dostupné {:.2} GiB z {:.2} GiB",
                gib(memory.available_kib()),
                gib(memory.total_kib())
            )
            .replace('.', ","),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_actual_usage_and_available_memory() {
        let view = MemoryView::from_sample(Memory::from_kib(8 << 20, 2 << 20));
        assert_eq!(view.percentage, "75,0 %");
        assert_eq!(view.details, "Dostupné 2,00 GiB z 8,00 GiB");
    }

    #[test]
    fn no_data_is_distinct_from_zero_usage() {
        let view = MemoryView::from_sample(None);
        assert!(!view.online);
        assert_eq!(view.percentage, "—");
    }
}
