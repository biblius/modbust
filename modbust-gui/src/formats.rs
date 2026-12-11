//! How register values are written: as the numbers they are, or, for floats,
//! as the pair of registers that holds one.
//!
//! A 32-bit float takes two registers and slaves disagree on which of the two
//! comes first and on the order of the bytes within them, so every order is a
//! format of its own.

/// The order in which the four bytes `A B C D` of a 32-bit float (`A` being the
/// most significant) are spread over two consecutive registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatOrder {
    /// `AB CD`: the high register first. What most documentation calls big-endian.
    Abcd,
    /// `CD AB`: the low register first.
    Cdab,
    /// `BA DC`: the high register first, bytes swapped within each register.
    Badc,
    /// `DC BA`: fully reversed.
    Dcba,
}

impl FloatOrder {
    /// The bytes in the order they sit in the registers, e.g. `"CD AB"`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Abcd => "AB CD",
            Self::Cdab => "CD AB",
            Self::Badc => "BA DC",
            Self::Dcba => "DC BA",
        }
    }

    /// The two registers that hold `value`, first register first.
    pub fn to_words(self, value: f32) -> [u16; 2] {
        let [a, b, c, d] = value.to_bits().to_be_bytes();
        let word = |high, low| u16::from_be_bytes([high, low]);
        match self {
            Self::Abcd => [word(a, b), word(c, d)],
            Self::Cdab => [word(c, d), word(a, b)],
            Self::Badc => [word(b, a), word(d, c)],
            Self::Dcba => [word(d, c), word(b, a)],
        }
    }

    /// The float held by two registers, first register first.
    pub fn value_of(self, words: [u16; 2]) -> f32 {
        let [first_high, first_low] = words[0].to_be_bytes();
        let [second_high, second_low] = words[1].to_be_bytes();
        let bytes = match self {
            Self::Abcd => [first_high, first_low, second_high, second_low],
            Self::Cdab => [second_high, second_low, first_high, first_low],
            Self::Badc => [first_low, first_high, second_low, second_high],
            Self::Dcba => [second_low, second_high, first_low, first_high],
        };
        f32::from_bits(u32::from_be_bytes(bytes))
    }
}

/// How register values are written in the result grid and the block editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegisterFormat {
    #[default]
    Unsigned,
    Signed,
    Hex,
    Binary,
    /// A 32-bit float over two registers.
    Float(FloatOrder),
}

impl RegisterFormat {
    pub const ALL: &'static [RegisterFormat] = &[
        Self::Unsigned,
        Self::Signed,
        Self::Hex,
        Self::Binary,
        Self::Float(FloatOrder::Abcd),
        Self::Float(FloatOrder::Cdab),
        Self::Float(FloatOrder::Badc),
        Self::Float(FloatOrder::Dcba),
    ];

    /// Stable name used to remember the choice; unrelated to what is displayed.
    pub fn id(self) -> &'static str {
        match self {
            Self::Unsigned => "unsigned",
            Self::Signed => "signed",
            Self::Hex => "hex",
            Self::Binary => "binary",
            Self::Float(FloatOrder::Abcd) => "float-abcd",
            Self::Float(FloatOrder::Cdab) => "float-cdab",
            Self::Float(FloatOrder::Badc) => "float-badc",
            Self::Float(FloatOrder::Dcba) => "float-dcba",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|format| format.id() == id)
    }

    /// How many consecutive registers make up one value.
    pub fn words(self) -> usize {
        match self {
            Self::Float(_) => 2,
            Self::Unsigned | Self::Signed | Self::Hex | Self::Binary => 1,
        }
    }

    /// The registers `raw` stands for, or why it does not. What
    /// [`format`](Self::format) produces always reads back as the same
    /// registers, except for the many bit patterns that are all "NaN".
    ///
    /// The integer formats take `0x` hexadecimal too, so a value can always be
    /// typed that way.
    pub fn parse(self, raw: &str) -> Result<Vec<u16>, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("is required".into());
        }
        if let Self::Float(order) = self {
            return parse_float(raw).map(|value| order.to_words(value).to_vec());
        }
        if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
            return parse_radix(hex, 16, "a hexadecimal number up to 0xFFFF")
                .map(|word| vec![word]);
        }
        match self {
            Self::Unsigned => raw
                .parse::<u16>()
                .map_err(|_| "must be a number from 0 to 65535".into()),
            Self::Signed => raw
                .parse::<i16>()
                .map(|value| value as u16)
                .map_err(|_| "must be a number from -32768 to 32767".into()),
            Self::Hex => parse_radix(raw, 16, "a hexadecimal number up to 0xFFFF"),
            Self::Binary => {
                // Groups of digits may be separated, as they are when shown.
                let digits: String = raw
                    .trim_start_matches("0b")
                    .chars()
                    .filter(|c| !c.is_whitespace() && *c != '_')
                    .collect();
                parse_radix(&digits, 2, "at most 16 binary digits")
            }
            Self::Float(_) => unreachable!("floats are parsed above"),
        }
        .map(|word| vec![word])
    }

    /// The value held by `words`, which must be [`words`](Self::words) long.
    pub fn format(self, words: &[u16]) -> String {
        let word = |index: usize| words.get(index).copied().unwrap_or(0);
        match self {
            Self::Unsigned => word(0).to_string(),
            Self::Signed => (word(0) as i16).to_string(),
            Self::Hex => format!("0x{:04X}", word(0)),
            // Bytes are separated so the two halves stay readable.
            Self::Binary => format!("{:08b} {:08b}", word(0) >> 8, word(0) & 0xFF),
            Self::Float(order) => format_float(order.value_of([word(0), word(1)])),
        }
    }

    /// How the format writes zero, which is what a register nobody set holds.
    pub fn zero(self) -> String {
        self.format(&[0, 0])
    }
}

impl std::fmt::Display for RegisterFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsigned => f.write_str("Unsigned decimal"),
            Self::Signed => f.write_str("Signed decimal"),
            Self::Hex => f.write_str("Hexadecimal"),
            Self::Binary => f.write_str("Binary"),
            Self::Float(order) => write!(f, "Float32 {}", order.label()),
        }
    }
}

fn parse_radix(digits: &str, radix: u32, expected: &str) -> Result<u16, String> {
    u16::from_str_radix(digits, radix).map_err(|_| format!("must be {expected}"))
}

fn parse_float(raw: &str) -> Result<f32, String> {
    let value: f32 = raw
        .parse()
        .map_err(|_| "must be a number, like 1.5 or 2e-3".to_owned())?;
    // Rust rounds what is too large to infinity; storing that unasked would be
    // a surprise, so only "inf" itself gets there.
    if value.is_infinite() && !raw.to_ascii_lowercase().contains("inf") {
        return Err("is too large for a 32-bit float".into());
    }
    Ok(value)
}

/// The shortest text that reads back as `value`: plain for everyday magnitudes,
/// scientific for the very large and small, so it always fits a cell.
fn format_float(value: f32) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    let magnitude = value.abs();
    if magnitude == 0.0 || (1e-4..1e7).contains(&magnitude) {
        format!("{value:?}")
    } else {
        format!("{value:e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FloatOrder::*;
    use RegisterFormat::*;

    const ALL_ORDERS: &[FloatOrder] = &[Abcd, Cdab, Badc, Dcba];

    #[test]
    fn every_format_reads_back_what_it_shows() {
        for &format in RegisterFormat::ALL {
            let samples: Vec<Vec<u16>> = match format.words() {
                1 => [0, 1, 0x00FF, 0x0102, 0x7FFF, 0x8000, 0xBEEF, u16::MAX]
                    .into_iter()
                    .map(|word| vec![word])
                    .collect(),
                // Words that are not NaN or infinity in any of the orders.
                _ => vec![
                    vec![0, 0],
                    vec![0x3F80, 0],
                    vec![0, 0x3F80],
                    vec![0x1234, 0x5678],
                    vec![0x4048, 0xF5C3],
                    vec![0xC2F6, 0xE979],
                    vec![0x0001, 0],
                ],
            };
            for words in samples {
                assert_eq!(
                    format.parse(&format.format(&words)),
                    Ok(words.clone()),
                    "{format:?} {words:?}"
                );
            }
        }
    }

    #[test]
    fn each_integer_format_reads_numbers_its_own_way() {
        let one = |format: RegisterFormat, raw: &str| format.parse(raw).map(|words| words[0]);
        assert_eq!(one(Unsigned, " 43 "), Ok(43));
        assert_eq!(one(Unsigned, "65535"), Ok(65535));
        assert_eq!(one(Signed, "-1"), Ok(0xFFFF));
        assert_eq!(one(Signed, "-32768"), Ok(0x8000));
        assert_eq!(one(Signed, "32767"), Ok(0x7FFF));
        assert_eq!(one(Hex, "BEEF"), Ok(0xBEEF));
        assert_eq!(one(Hex, "beef"), Ok(0xBEEF));
        assert_eq!(one(Hex, "0x00ff"), Ok(0xFF));
        assert_eq!(one(Binary, "1"), Ok(1));
        assert_eq!(one(Binary, "00000001 00000010"), Ok(0x0102));
        assert_eq!(one(Binary, "0000_0001_0000_0010"), Ok(0x0102));
        assert_eq!(one(Binary, "0b101"), Ok(5));

        // 0x always means hexadecimal, so any integer format can be typed that way.
        for format in [Unsigned, Signed, Hex, Binary] {
            assert_eq!(one(format, "0x2B"), Ok(43), "{format:?}");
        }

        assert!(Unsigned.parse("65536").is_err());
        assert!(Unsigned.parse("-1").is_err());
        assert!(Signed.parse("32768").is_err());
        assert!(Signed.parse("-32769").is_err());
        assert!(Hex.parse("10000").is_err());
        assert!(Hex.parse("G").is_err());
        assert!(Binary.parse("2").is_err());
        assert!(Binary.parse("10000000000000000").is_err());
    }

    #[test]
    fn no_format_reads_nothing_or_nonsense() {
        for &format in RegisterFormat::ALL {
            for bad in ["", "  ", "x", "0x", "0x10000", "1.5.5"] {
                assert!(format.parse(bad).is_err(), "{format:?} {bad:?}");
            }
        }
    }

    #[test]
    fn the_orders_spread_a_float_over_two_registers() {
        // 1.0 is 0x3F800000, the bytes 3F 80 00 00.
        assert_eq!(Abcd.to_words(1.0), [0x3F80, 0x0000]);
        assert_eq!(Cdab.to_words(1.0), [0x0000, 0x3F80]);
        assert_eq!(Badc.to_words(1.0), [0x803F, 0x0000]);
        assert_eq!(Dcba.to_words(1.0), [0x0000, 0x803F]);
        // -123.456 is 0xC2F6E979: all four bytes differ, so no order can hide a mix-up.
        assert_eq!(Abcd.to_words(-123.456), [0xC2F6, 0xE979]);
        assert_eq!(Cdab.to_words(-123.456), [0xE979, 0xC2F6]);
        assert_eq!(Badc.to_words(-123.456), [0xF6C2, 0x79E9]);
        assert_eq!(Dcba.to_words(-123.456), [0x79E9, 0xF6C2]);

        for &order in ALL_ORDERS {
            for value in [0.0, 1.0, -1.5, 123.456, f32::MAX, f32::MIN_POSITIVE, 1e-30] {
                assert_eq!(order.value_of(order.to_words(value)), value);
            }
        }
    }

    #[test]
    fn a_float_format_uses_two_registers() {
        for &format in RegisterFormat::ALL {
            let expected = if matches!(format, Float(_)) { 2 } else { 1 };
            assert_eq!(format.words(), expected, "{format:?}");
        }
        assert_eq!(Float(Abcd).format(&[0x42F6, 0xE979]), "123.456");
        assert_eq!(Float(Cdab).format(&[0xE979, 0x42F6]), "123.456");
        assert_eq!(Float(Badc).format(&[0xF642, 0x79E9]), "123.456");
        assert_eq!(Float(Dcba).format(&[0x79E9, 0xF642]), "123.456");
        assert_eq!(Float(Abcd).parse("123.456"), Ok(vec![0x42F6, 0xE979]));
        assert_eq!(Float(Cdab).parse("123.456"), Ok(vec![0xE979, 0x42F6]));
        assert_eq!(Float(Abcd).zero(), "0.0");
        assert_eq!(Hex.zero(), "0x0000");
    }

    #[test]
    fn floats_are_written_so_they_fit_a_cell() {
        let shown = format_float;
        assert_eq!(shown(1.0), "1.0");
        assert_eq!(shown(-0.5), "-0.5");
        assert_eq!(shown(123.456), "123.456");
        assert_eq!(shown(1234567.0), "1234567.0");
        assert_eq!(shown(0.0), "0.0");
        // Plain digits would run to dozens of characters here.
        assert_eq!(shown(f32::MAX), "3.4028235e38");
        assert_eq!(shown(1e7), "1e7");
        assert_eq!(shown(0.00001), "1e-5");
        assert_eq!(shown(f32::MIN_POSITIVE), "1.1754944e-38");
        assert_eq!(shown(f32::NAN), "NaN");
        assert_eq!(shown(f32::INFINITY), "inf");
        assert_eq!(shown(f32::NEG_INFINITY), "-inf");
        for value in [f32::MAX, f32::MIN, f32::MIN_POSITIVE, 1e-45, 16777217.0] {
            assert!(shown(value).len() <= 14, "{}", shown(value));
        }
    }

    #[test]
    fn floats_are_read_from_ordinary_notation() {
        let value = |raw: &str| {
            Float(Abcd)
                .parse(raw)
                .map(|words| Abcd.value_of([words[0], words[1]]))
        };
        assert_eq!(value("1.5"), Ok(1.5));
        assert_eq!(value(" -2 "), Ok(-2.0));
        assert_eq!(value("2e-3"), Ok(0.002));
        assert_eq!(value("1E3"), Ok(1000.0));
        assert_eq!(value(".5"), Ok(0.5));
        assert_eq!(value("inf"), Ok(f32::INFINITY));
        assert_eq!(value("-Infinity"), Ok(f32::NEG_INFINITY));
        assert!(value("nan").unwrap().is_nan());

        // Too large to be a float is not quietly turned into infinity.
        assert!(value("1e50").is_err());
        assert!(value("-1e50").is_err());
        assert!(value("1,5").is_err());
        assert!(value("0x3F800000").is_err());
        assert!(value("one").is_err());
    }

    #[test]
    fn format_ids_round_trip() {
        for &format in RegisterFormat::ALL {
            assert_eq!(RegisterFormat::from_id(format.id()), Some(format));
        }
        let ids: std::collections::HashSet<_> =
            RegisterFormat::ALL.iter().map(|f| f.id()).collect();
        assert_eq!(ids.len(), RegisterFormat::ALL.len());
        assert_eq!(RegisterFormat::from_id(""), None);
        assert_eq!(RegisterFormat::from_id("Hex"), None);
        assert_eq!(RegisterFormat::from_id("float"), None);
    }

    #[test]
    fn integer_formats() {
        assert_eq!(Unsigned.format(&[0xFFFE]), "65534");
        assert_eq!(Signed.format(&[0xFFFE]), "-2");
        assert_eq!(Signed.format(&[0x8000]), "-32768");
        assert_eq!(Hex.format(&[0x022B]), "0x022B");
        assert_eq!(Hex.zero(), "0x0000");
        assert_eq!(Binary.format(&[0x022B]), "00000010 00101011");
        assert_eq!(Binary.zero(), "00000000 00000000");
        assert_eq!(Binary.format(&[0xFFFE]), "11111111 11111110");
    }

    #[test]
    fn formats_are_named_for_the_picker() {
        assert_eq!(Unsigned.to_string(), "Unsigned decimal");
        assert_eq!(Float(Abcd).to_string(), "Float32 AB CD");
        assert_eq!(Float(Cdab).to_string(), "Float32 CD AB");
        assert_eq!(Float(Badc).to_string(), "Float32 BA DC");
        assert_eq!(Float(Dcba).to_string(), "Float32 DC BA");
    }
}
