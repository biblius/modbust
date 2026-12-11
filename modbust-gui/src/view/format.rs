use std::time::Duration;

/// Round-trip time with a unit that keeps a few significant digits.
pub fn round_trip(duration: Duration) -> String {
    let micros = duration.as_micros();
    if micros < 1000 {
        format!("{micros} µs")
    } else {
        format!("{:.1} ms", duration.as_secs_f64() * 1000.0)
    }
}

/// A PDU as hex bytes, cut short when it is long. A block write can carry 250
/// bytes, which would not fit a line; the log has all of them.
pub fn pdu_preview(pdu: &[u8]) -> String {
    const SHOWN: usize = 16;
    if pdu.len() <= SHOWN {
        return modbust_core::function::format_pdu(pdu);
    }
    format!(
        "{} … ({} bytes)",
        modbust_core::function::format_pdu(&pdu[..SHOWN]),
        pdu.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_pdus_are_cut_short() {
        assert_eq!(pdu_preview(&[0x03, 0, 1, 0, 2]), "03 00 01 00 02");
        assert_eq!(pdu_preview(&[0xAB; 16]).split(' ').count(), 16);
        let long = pdu_preview(&[0xAB; 20]);
        assert!(long.ends_with("… (20 bytes)"), "{long}");
        assert_eq!(long.matches("AB").count(), 16);
    }

    #[test]
    fn picks_unit() {
        assert_eq!(round_trip(Duration::from_micros(180)), "180 µs");
        assert_eq!(round_trip(Duration::from_micros(2345)), "2.3 ms");
    }
}
