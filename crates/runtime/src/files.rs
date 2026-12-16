/// How many files the system lets this process open, where it can be read. `None` when unknown or unlimited.
pub fn open_files_limit() -> Option<u64> {
    let limits = std::fs::read_to_string("/proc/self/limits").ok()?;
    parse_open_files_limit(&limits)
}

fn parse_open_files_limit(limits: &str) -> Option<u64> {
    let line = limits.lines().find(|line| line.starts_with("Max open files"))?;
    line.split_whitespace().nth(3)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Limit                     Soft Limit           Hard Limit           Units\n\
                          Max open files            1024                 524288               files\n";

    #[test]
    fn reads_the_soft_limit() {
        assert_eq!(parse_open_files_limit(SAMPLE), Some(1024));
    }

    #[test]
    fn unlimited_is_not_a_number() {
        assert_eq!(
            parse_open_files_limit("Max open files            unlimited            unlimited            files"),
            None
        );
    }
}
