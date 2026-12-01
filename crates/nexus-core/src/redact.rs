//! Debug wrappers for secrets: a password or passphrase never reaches a log
//! or a panic message through `{:?}`.

use std::fmt;

/// Prints `<redacted>`, or `<empty>` when there is nothing to hide.
pub struct Secret<'a>(pub &'a str);

impl fmt::Debug for Secret<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "<empty>" } else { "<redacted>" })
    }
}

/// `Secret` for an optional value: `None` stays `None`.
pub struct SecretOpt<'a>(pub &'a Option<String>);

impl fmt::Debug for SecretOpt<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            None => f.write_str("None"),
            Some(s) => write!(f, "Some({:?})", Secret(s)),
        }
    }
}
