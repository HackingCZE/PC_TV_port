use std::{fs, io};
use tv_core::memory::Memory;

pub fn memory() -> io::Result<Memory> {
    parse_memory(&fs::read_to_string("/proc/meminfo")?)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn parse_memory(text: &str) -> Option<Memory> {
    let field = |key| {
        let value = text.lines().find_map(|line| line.strip_prefix(key))?;
        value.trim().strip_suffix("kB")?.trim().parse().ok()
    };
    Memory::from_kib(field("MemTotal:")?, field("MemAvailable:")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_available_instead_of_free() {
        let input = "MemTotal:   8000 kB\nMemFree: 500 kB\nMemAvailable:  3000 kB\n";
        assert_eq!(parse_memory(input), Memory::from_kib(8000, 3000));
    }

    #[test]
    fn missing_or_broken_data_does_not_trigger_a_warning() {
        assert!(parse_memory("MemTotal: 100 kB").is_none());
        assert!(parse_memory("MemTotal: 100 kB\nMemAvailable: bad kB").is_none());
    }
}
