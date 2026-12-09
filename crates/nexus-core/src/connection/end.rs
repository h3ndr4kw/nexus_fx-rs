//! How a terminal session ended (Dart `models/session_end_info.dart`).

use chrono::{Local, NaiveDateTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndKind {
    Exited,
    Signaled,
    ConnectionLost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEnd {
    pub kind: EndKind,
    /// Exit status; 255 when the connection was lost, as OpenSSH reports it.
    pub code: Option<i32>,
    /// Short cause for the badge, such as "Normal exit" or "Broken pipe".
    pub reason: String,
    pub at: NaiveDateTime,
}

impl SessionEnd {
    fn new(kind: EndKind, code: Option<i32>, reason: String) -> SessionEnd {
        SessionEnd { kind, code, reason, at: Local::now().naive_local() }
    }

    pub fn exited(code: i32) -> SessionEnd {
        let reason = if code == 0 { "Normal exit" } else { "Exit status" };
        SessionEnd::new(EndKind::Exited, Some(code), reason.to_owned())
    }

    /// `signal` without its `SIG` prefix, as SSH sends it.
    pub fn signaled(signal: &str) -> SessionEnd {
        SessionEnd::new(EndKind::Signaled, None, format!("SIG{signal}"))
    }

    /// `cause` is the transport or socket error, when one was reported.
    pub fn connection_lost(cause: Option<&str>) -> SessionEnd {
        SessionEnd::new(EndKind::ConnectionLost, Some(255), describe_connection_error(cause).to_owned())
    }

    pub fn is_connection_lost(&self) -> bool {
        self.kind == EndKind::ConnectionLost
    }

    pub fn is_normal_exit(&self) -> bool {
        self.kind == EndKind::Exited && self.code == Some(0)
    }

    pub fn title(&self) -> &'static str {
        if self.is_connection_lost() { "Connection lost" } else { "Session ended" }
    }

    pub fn badge(&self) -> String {
        match self.code {
            Some(code) => format!("{} ({code})", self.reason),
            None => self.reason.clone(),
        }
    }
}

/// Maps a socket or transport error to the wording OpenSSH users know. Dart
/// writes an OS error number as `errno = N`, Rust as `os error N`.
pub fn describe_connection_error(cause: Option<&str>) -> &'static str {
    let Some(cause) = cause else { return "Connection closed" };
    let text = cause.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let errno = |numbers: &[u32]| {
        numbers.iter().any(|n| {
            [format!("errno = {n}"), format!("os error {n})")].iter().any(|w| text.contains(w))
        })
    };
    if says(&["broken pipe"]) || errno(&[32]) {
        "Broken pipe"
    } else if says(&["reset"]) || errno(&[10054, 104]) {
        "Connection reset"
    } else if says(&["aborted"]) || errno(&[10053]) {
        "Connection aborted"
    } else if says(&["timed out", "timeout"]) || errno(&[10060, 121]) {
        "Timed out"
    } else {
        "Connection closed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_zero_is_a_normal_exit() {
        let end = SessionEnd::exited(0);
        assert!(end.is_normal_exit() && !end.is_connection_lost());
        assert_eq!((end.title(), end.badge().as_str()), ("Session ended", "Normal exit (0)"));
    }

    #[test]
    fn a_nonzero_exit_has_its_code_in_the_badge() {
        let end = SessionEnd::exited(2);
        assert!(!end.is_normal_exit());
        assert_eq!((end.kind, end.badge().as_str()), (EndKind::Exited, "Exit status (2)"));
    }

    #[test]
    fn a_signal_has_no_code() {
        let end = SessionEnd::signaled("KILL");
        assert_eq!((end.code, end.title(), end.badge().as_str()), (None, "Session ended", "SIGKILL"));
    }

    #[test]
    fn a_lost_connection_is_code_255() {
        let end = SessionEnd::connection_lost(None);
        assert!(end.is_connection_lost());
        assert_eq!((end.title(), end.badge().as_str()), ("Connection lost", "Connection closed (255)"));
    }

    #[test]
    fn connection_errors_are_worded_as_openssh_users_know_them() {
        for (cause, wording) in [
            (None, "Connection closed"),
            (Some("SocketException: Broken pipe"), "Broken pipe"),
            (Some("OS Error: errno = 32"), "Broken pipe"),
            (Some("Connection reset by peer"), "Connection reset"),
            (Some("OS Error: errno = 10054"), "Connection reset"),
            (Some("OS Error: errno = 104"), "Connection reset"),
            (Some("connection aborted"), "Connection aborted"),
            (Some("OS Error: errno = 10053"), "Connection aborted"),
            (Some("Connection timed out"), "Timed out"),
            (Some("Keepalive timeout"), "Timed out"),
            (Some("OS Error: errno = 10060"), "Timed out"),
            (Some("OS Error: errno = 121"), "Timed out"),
            // Windows words these in the system language; the number stays.
            (Some("Koneksi ditutup paksa. (os error 10054)"), "Connection reset"),
            (Some("x (os error 10053)"), "Connection aborted"),
            (Some("x (os error 10060)"), "Timed out"),
            (Some("x (os error 320)"), "Connection closed"),
            (Some("something else"), "Connection closed"),
        ] {
            assert_eq!(describe_connection_error(cause), wording, "{cause:?}");
        }
    }
}
