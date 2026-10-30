use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use chrono::Utc;
use regex::Regex;

fn ansi_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[@-_]")
            .expect("valid ANSI regex")
    })
}

/// Strips ANSI CSI, OSC, and 2-byte escape sequences while preserving plain text and newlines.
pub fn strip_ansi(input: &str) -> String {
    ansi_regex().replace_all(input, "").into_owned()
}

pub fn sanitize_filename_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "session".to_string()
    } else {
        cleaned
    }
}

pub struct SshSessionLogger {
    file_path: PathBuf,
    file: Option<File>,
    closed: bool,
}

impl SshSessionLogger {
    pub fn open(
        log_dir: &Path,
        session_name: &str,
        host: &str,
        port: u16,
        jump_host: Option<&str>,
    ) -> std::io::Result<Self> {
        fs::create_dir_all(log_dir)?;
        let now = Utc::now();
        let ts = now.format("%Y%m%d_%H%M%S");
        let safe_name = sanitize_filename_component(session_name);
        let file_path = log_dir.join(format!("ssh_{}_{}.log", safe_name, ts));

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file_path)?;

        writeln!(
            file,
            "================================================================================"
        )?;
        writeln!(file, "NexusFX Session Log")?;
        writeln!(file, "Session   : {}", session_name)?;
        writeln!(file, "Target    : {}:{}", host, port)?;
        writeln!(
            file,
            "Jump Host : {}",
            jump_host.filter(|j| !j.is_empty()).unwrap_or("Direct")
        )?;
        writeln!(file, "Started   : {}", now.to_rfc3339())?;
        writeln!(
            file,
            "================================================================================"
        )?;
        file.flush()?;

        Ok(Self {
            file_path,
            file: Some(file),
            closed: false,
        })
    }

    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    pub fn write_raw_output(&mut self, chunk: &str) -> std::io::Result<()> {
        if self.closed {
            return Ok(());
        }
        let cleaned = strip_ansi(chunk);
        if let Some(f) = &mut self.file {
            f.write_all(cleaned.as_bytes())?;
            f.flush()?;
        }
        Ok(())
    }

    pub fn close(&mut self) -> std::io::Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        if let Some(mut f) = self.file.take() {
            let now = Utc::now();
            writeln!(f)?;
            writeln!(
                f,
                "================================================================================"
            )?;
            writeln!(f, "Ended     : {}", now.to_rfc3339())?;
            writeln!(
                f,
                "================================================================================"
            )?;
            f.flush()?;
        }
        Ok(())
    }
}

impl Drop for SshSessionLogger {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[derive(Debug, Clone)]
pub struct SshLogService {
    log_dir: PathBuf,
}

impl Default for SshLogService {
    fn default() -> Self {
        Self::new(PathBuf::from("logs"))
    }
}

impl SshLogService {
    pub fn new(log_dir: PathBuf) -> Self {
        Self { log_dir }
    }

    pub fn log_dir(&self) -> &Path {
        &self.log_dir
    }

    pub fn start_session_log(
        &self,
        enabled: bool,
        session_name: &str,
        host: &str,
        port: u16,
        jump_host: Option<&str>,
    ) -> std::io::Result<Option<SshSessionLogger>> {
        if !enabled {
            return Ok(None);
        }
        let logger = SshSessionLogger::open(&self.log_dir, session_name, host, port, jump_host)?;
        Ok(Some(logger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_removes_csi_osc_and_preserves_plain_text() {
        let raw = "\x1b]0;root@core-node: ~\x07\x1b[1;32mroot@core-node\x1b[0m:\x1b[1;34m~\x1b[0m# uptime\r\n 13:30:00 up 42 days\r\n\x1b[2J\x1b[H";
        let stripped = strip_ansi(raw);
        assert_eq!(stripped, "root@core-node:~# uptime\r\n 13:30:00 up 42 days\r\n");
    }

    #[test]
    fn ssh_session_logger_writes_header_stripped_chunks_and_footer() {
        let temp_dir = std::env::temp_dir().join(format!(
            "nexus_fx_log_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let svc = SshLogService::new(temp_dir.clone());
        let mut logger = svc
            .start_session_log(true, "PROD OAM #1", "10.20.30.40", 22, Some("10.0.0.1"))
            .unwrap()
            .expect("logger should be created when enabled");

        let path = logger.file_path().to_path_buf();
        logger
            .write_raw_output("\x1b[32mConnected to PROD OAM\x1b[0m\nroot@oam:~# ")
            .unwrap();
        logger.close().unwrap();

        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("Session   : PROD OAM #1"));
        assert!(content.contains("Target    : 10.20.30.40:22"));
        assert!(content.contains("Jump Host : 10.0.0.1"));
        assert!(content.contains("Connected to PROD OAM\nroot@oam:~# "));
        assert!(!content.contains("\x1b[32m"));
        assert!(content.contains("Ended     :"));

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
