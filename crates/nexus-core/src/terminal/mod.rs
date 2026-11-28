//! Terminal emulation. The ghostty-vt engine arrives in Task 8; `probe`
//! only proves the native library links and runs.

use ghostty_vt::fmt::{Format, Formatter, FormatterOptions};
use ghostty_vt::terminal::{Options, Terminal};

/// Writes a fixed string into an 80x24 ghostty-vt terminal and returns the
/// screen as plain text. Removed in Task 8.
pub fn probe() -> Result<String, String> {
    let mut term = Terminal::new(Options {
        cols: 80,
        rows: 24,
        max_scrollback: 0,
    })
    .map_err(|e| format!("terminal: {e:?}"))?;
    term.vt_write(b"ghostty-vt ok");
    let mut formatter = Formatter::new(&term, FormatterOptions::new().with_format(Format::Plain))
        .map_err(|e| format!("formatter: {e:?}"))?;
    let bytes = formatter
        .format_alloc()
        .map_err(|e| format!("format: {e:?}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_round_trips_text_through_ghostty() {
        assert_eq!(probe().unwrap().trim_end(), "ghostty-vt ok");
    }
}
