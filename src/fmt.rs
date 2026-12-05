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

#[cfg(test)]
mod tests {
    use super::format_rate;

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
