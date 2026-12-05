use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;

/// Cumulative byte counters of one adapter.
#[derive(Clone, Copy)]
pub struct Totals {
    pub id: u64,
    pub rx: u64,
    pub tx: u64,
}

fn keep(row: &MIB_IF_ROW2) -> bool {
    // Bit 0 of the flags is HardwareInterface.
    row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
        && row.Type != IF_TYPE_SOFTWARE_LOOPBACK
        && row.OperStatus == IfOperStatusUp
}

pub fn totals() -> Option<Vec<Totals>> {
    // SAFETY: on success `table` holds NumEntries contiguous rows (Table is a flexible array) until FreeMibTable; `rows` is not used after the free.
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table) != 0 {
            return None;
        }
        let first = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
        let rows = std::slice::from_raw_parts(first, (*table).NumEntries as usize);
        let totals = rows
            .iter()
            .filter(|row| keep(row))
            .map(|row| Totals {
                id: row.InterfaceLuid.Value,
                rx: row.InOctets,
                tx: row.OutOctets,
            })
            .collect();
        FreeMibTable(table.cast());
        Some(totals)
    }
}

/// (down, up) in bytes per second. Deltas are per adapter, so one that appears does not
/// add its lifetime count as a spike, and one that resets reads 0.
pub fn rate(prev: &[Totals], cur: &[Totals], elapsed_ms: u64) -> (f64, f64) {
    if elapsed_ms == 0 {
        return (0.0, 0.0);
    }
    let (rx, tx) = cur
        .iter()
        .filter_map(|c| prev.iter().find(|p| p.id == c.id).map(|p| (p, c)))
        .fold((0u64, 0u64), |(rx, tx), (p, c)| {
            (
                rx + c.rx.saturating_sub(p.rx),
                tx + c.tx.saturating_sub(p.tx),
            )
        });
    let per_sec = |bytes: u64| bytes as f64 * 1000.0 / elapsed_ms as f64;
    (per_sec(rx), per_sec(tx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: u64, rx: u64, tx: u64) -> Totals {
        Totals { id, rx, tx }
    }

    #[test]
    fn normal_delta() {
        assert_eq!(
            rate(&[t(1, 100, 50)], &[t(1, 2100, 550)], 2000),
            (1000.0, 250.0)
        );
    }

    #[test]
    fn counter_reset_new_adapter_and_zero_elapsed() {
        assert_eq!(rate(&[t(1, 500, 500)], &[t(1, 10, 10)], 1000), (0.0, 0.0));
        assert_eq!(
            rate(&[t(1, 0, 0)], &[t(1, 5, 5), t(2, 999, 999)], 1000),
            (5.0, 5.0)
        );
        assert_eq!(rate(&[t(1, 0, 0)], &[t(1, 5, 5)], 0), (0.0, 0.0));
    }

    #[test]
    fn filter_keeps_only_up_hardware() {
        // SAFETY: MIB_IF_ROW2 is plain data; all-zero is a valid value.
        let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
        row.OperStatus = IfOperStatusUp;
        assert!(!keep(&row), "not hardware");
        row.InterfaceAndOperStatusFlags._bitfield = 1;
        assert!(keep(&row));
        row.Type = IF_TYPE_SOFTWARE_LOOPBACK;
        assert!(!keep(&row), "loopback");
        row.Type = 6;
        row.OperStatus = 2;
        assert!(!keep(&row), "down");
    }
}
