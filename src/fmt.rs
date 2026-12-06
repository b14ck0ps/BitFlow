/// Bytes per second as short text, 1 KB = 1024 B.
pub fn format_rate(bytes_per_sec: f64) -> String {
    let mut value = bytes_per_sec.max(0.0);
    if value.round() < 1024.0 {
        return format!("{value:.0} B/s");
    }
    let mut unit = "KB";
    value /= 1024.0;
    for next in ["MB", "GB"] {
        if value.round() < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    // 9.95 and up would print as "10.0".
    let decimals = usize::from(value < 9.95);
    format!("{value:.decimals$} {unit}/s")
}

/// Bytes per second as megabits per second, 1 Mb = 10^6 bits: always one unit, so the text stays short.
pub fn format_mbps(bytes_per_sec: f64) -> String {
    let value = bytes_per_sec.max(0.0) * 8.0 / 1e6;
    // 9.95 and up would print as "10.0".
    let decimals = usize::from(value < 9.95);
    format!("{value:.decimals$} Mb/s")
}

#[cfg(test)]
mod tests {
    use super::{format_mbps, format_rate};

    #[test]
    fn megabits() {
        for (input, expected) in [
            (0.0, "0.0 Mb/s"),
            (125_000.0, "1.0 Mb/s"),
            (1_250_000.0, "10 Mb/s"),
            (15_000_000.0, "120 Mb/s"),
        ] {
            assert_eq!(format_mbps(input), expected, "{input}");
        }
    }

    #[test]
    fn boundaries() {
        for (input, expected) in [
            (0.0, "0 B/s"),
            (512.0, "512 B/s"),
            (1023.0, "1023 B/s"),
            (1023.7, "1.0 KB/s"),
            (1024.0, "1.0 KB/s"),
            (10_239.0, "10 KB/s"),
            (122_880.0, "120 KB/s"),
            (1_048_575.0, "1.0 MB/s"),
            (1_048_576.0, "1.0 MB/s"),
            (2_516_582.0, "2.4 MB/s"),
            (1_073_741_824.0, "1.0 GB/s"),
        ] {
            assert_eq!(format_rate(input), expected, "{input}");
        }
    }
}
