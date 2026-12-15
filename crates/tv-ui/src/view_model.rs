use crate::i18n::t;
use tv_core::memory::Memory;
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
                details: t("memory.wait").into(),
            };
        };
        let gib = |kib: u64| kib as f64 / 1_048_576.0;
        Self {
            online: true,
            above_limit: memory.above_limit(),
            percentage: format!("{:.1} %", memory.used_percent()).replace('.', t("decimal")),
            usage: (memory.used_percent() / 100.0) as f32,
            details: t("memory.details")
                .replace(
                    "{free}",
                    &format!("{:.2}", gib(memory.available_kib())).replace('.', t("decimal")),
                )
                .replace(
                    "{total}",
                    &format!("{:.2}", gib(memory.total_kib())).replace('.', t("decimal")),
                ),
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
