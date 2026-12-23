//! The CSV format of the scan log (SPEC §10.3): RFC 4180 records, the formula-injection
//! guard, file names that cannot leave their folder, and reading back what was written.

/// UTF-8 byte order mark, so that Excel reads the file as UTF-8.
pub const BOM: &[u8] = b"\xef\xbb\xbf";

/// Longest profile slug in a file name, in characters.
const MAX_SLUG_CHARS: usize = 40;

/// The first characters that make a spreadsheet read a value as a formula, or may: the
/// full-width signs are included as a precaution. The phone's export has the same list.
const FORMULA_STARTS: [char; 11] = [
    '=', '+', '-', '@', '\t', '\r', '\n', '\u{ff1d}', '\u{ff0b}', '\u{ff0d}', '\u{ff20}',
];

/// A value that a spreadsheet would read as a formula gets a leading `'`.
fn guarded(value: &str) -> String {
    if value.starts_with(FORMULA_STARTS) {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

/// Quoted when it holds a quote, a line break or a character that some spreadsheet takes for
/// a separator, whichever separator the file uses: a comma file opened where the separator
/// is the semicolon must not be split into a new cell that starts a formula.
fn quoted(value: &str) -> String {
    if value.contains([',', ';', '\t', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

/// One record, ended by CRLF.
pub fn record<S: AsRef<str>>(values: &[S], separator: char, guard: bool) -> String {
    let mut out = String::new();
    for (i, value) in values.iter().enumerate() {
        if i > 0 {
            out.push(separator);
        }
        let value = value.as_ref();
        if guard {
            out.push_str(&quoted(&guarded(value)));
        } else {
            out.push_str(&quoted(value));
        }
    }
    out.push_str("\r\n");
    out
}

/// The complete records of `text`: those ended by a line break. A record cut short by a
/// crash is not one.
pub fn records(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut record = Vec::new();
    let mut value = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c != '"' {
                value.push(c);
            } else if chars.peek() == Some(&'"') {
                chars.next();
                value.push('"');
            } else {
                in_quotes = false;
            }
        } else if c == '"' && value.is_empty() {
            in_quotes = true;
        } else if c == separator {
            record.push(std::mem::take(&mut value));
        } else if c == '\n' {
            record.push(std::mem::take(&mut value));
            out.push(std::mem::take(&mut record));
        } else if c != '\r' {
            value.push(c);
        }
    }
    out
}

/// Names Windows keeps for devices, whatever the extension.
fn reserved(name: &str) -> bool {
    matches!(name, "con" | "prn" | "aux" | "nul")
        || name
            .strip_prefix("com")
            .or_else(|| name.strip_prefix("lpt"))
            .is_some_and(|n| n.chars().count() == 1 && n.chars().all(char::is_numeric))
}

/// The part of a file name that stands for a profile: letters and digits, everything else
/// one `-`. It cannot name another folder (no separators, no dots), and it has no `_`, which
/// marks the suffix of a further file of the day.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out: String = out.chars().take(MAX_SLUG_CHARS).collect();
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("profile");
    } else if reserved(&out) {
        out.push_str("-profile");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_quoted_as_rfc_4180_says_and_read_back() {
        let values = [
            "plain",
            "a,b",
            "a;b",
            "say \"hi\"",
            "two\r\nlines",
            "",
            " x ",
        ];
        for separator in [',', ';'] {
            let line = record(&values, separator, false);
            assert!(line.ends_with("\r\n"), "{line}");
            assert_eq!(records(&line, separator), vec![values.to_vec()]);
        }
        assert_eq!(
            record(&["a", "b c", "d\"e"], ';', false),
            "a;b c;\"d\"\"e\"\r\n"
        );
        assert_eq!(record(&["1,5", "x"], ';', false), "\"1,5\";x\r\n");
    }

    #[test]
    fn a_formula_is_defused_only_with_the_guard() {
        // A line break, and the full-width signs some spreadsheets read as the plain ones.
        for value in [
            "=1+1",
            "+34",
            "-5",
            "@cmd",
            "\tx",
            "\rx",
            "\nx",
            "\u{ff1d}1+1",
            "\u{ff0b}34",
            "\u{ff0d}5",
            "\u{ff20}cmd",
        ] {
            let on = records(&record(&[value], ',', true), ',');
            assert_eq!(on[0][0], format!("'{value}"), "{value:?}");
            let off = records(&record(&[value], ',', false), ',');
            assert_eq!(off[0][0], value, "{value:?}");
        }
        assert_eq!(record(&["a=1"], ',', true), "a=1\r\n");
        assert_eq!(record(&["=A1,B1"], ',', true), "\"'=A1,B1\"\r\n");
    }

    #[test]
    fn a_record_cut_short_is_not_read() {
        assert_eq!(records("a,b\r\nc,d", ','), vec![vec!["a", "b"]]);
        assert_eq!(records("a,b\r\nc,\"d\r\n", ','), vec![vec!["a", "b"]]);
    }

    #[test]
    fn a_profile_name_cannot_leave_the_folder_or_name_a_device() {
        for (name, expected) in [
            ("Inventory", "inventory"),
            ("../../etc/passwd", "etc-passwd"),
            ("C:\\Windows\\x", "c-windows-x"),
            ("Stock A_2 (new).", "stock-a-2-new"),
            ("Almacén Ñ", "almacén-ñ"),
            ("..", "profile"),
            ("", "profile"),
            ("CON", "con-profile"),
            ("com1", "com1-profile"),
            ("LPT¹", "lpt¹-profile"),
            ("common", "common"),
        ] {
            assert_eq!(slug(name), expected, "{name:?}");
        }
        assert_eq!(slug(&"a".repeat(200)).len(), MAX_SLUG_CHARS);
        assert_eq!(slug(&format!("{} b", "a".repeat(39))), "a".repeat(39));
    }
}
