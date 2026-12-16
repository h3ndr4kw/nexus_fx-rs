//! Changing what a folder of a node holds. SFTP does it where it can, and
//! the shell where SFTP cannot or will not: a folder with what it holds,
//! a node without SFTP, tmsh.
//!
//! A shell command ends by saying how it ended. The exit status of the
//! channel is not asked: tmsh's `run util bash` does not pass bash's on,
//! and Dart, which asks nothing, reports a refused `rm` as done.

use russh_sftp::client::SftpSession;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::{OpenFlags, StatusCode};
use tokio::io::AsyncWriteExt;

use super::{RemoteLink, Road};
use crate::files::local::{FilesError, remote_child};
use crate::files::shell::shell_quote;

/// The line a command ends with, before its status.
const MARKER: &str = "__NEXUS_RC__";

/// `command` with its errors among its output and its status at the end.
pub(crate) fn marked(command: &str) -> String {
    format!("{{ {command}; }} 2>&1; echo \"{MARKER}$?\"")
}

/// The first line of what a command said, without the name of the
/// command in front.
pub(super) fn reason(output: &str) -> Option<String> {
    let line = output.lines().map(str::trim).find(|l| !l.is_empty())?;
    let said = ["rm: ", "mv: ", "mkdir: ", "bash: ", "sh: "].iter().find_map(|p| line.strip_prefix(p)).unwrap_or(line);
    Some(said.to_string())
}

impl RemoteLink {
    pub(super) fn sftp(&self) -> Option<&SftpSession> {
        match &self.road {
            Road::Sftp(sftp) => Some(sftp),
            Road::Shell | Road::Tmsh => None,
        }
    }

    /// Runs `command` and gives its status and what it said.
    pub(super) async fn said(&self, command: &str) -> Result<(u32, String), FilesError> {
        let out = self.run(&marked(command)).await?;
        if let Some(at) = out.stdout.rfind(MARKER)
            && let Some(status) = out.stdout[at + MARKER.len()..].trim().parse().ok()
        {
            return Ok((status, out.stdout[..at].to_string()));
        }
        let said = reason(&out.stderr).or_else(|| reason(&out.stdout));
        Err(FilesError(said.unwrap_or_else(|| format!("{} did not say how the command ended", self.host()))))
    }

    /// Runs `command`; a status that is not 0 is its error.
    pub(super) async fn do_in_shell(&self, command: &str) -> Result<(), FilesError> {
        match self.said(command).await? {
            (0, _) => Ok(()),
            (status, output) => Err(FilesError(reason(&output).unwrap_or_else(|| format!("The command ended with status {status}")))),
        }
    }

    /// `by_sftp`'s failure is answered by the shell, where there is one:
    /// a server's SFTP may be fenced in, and the shell says why it could
    /// not.
    pub(super) async fn or_shell(&self, by_sftp: Result<(), SftpError>, command: &str) -> Result<(), FilesError> {
        match by_sftp {
            Ok(()) => Ok(()),
            Err(_) if self.shell => self.do_in_shell(command).await,
            Err(e) => Err(FilesError(e.to_string())),
        }
    }

    /// Whether there is something at `path`, a link that leads nowhere too.
    pub async fn exists(&self, path: &str) -> Result<bool, FilesError> {
        if let Some(sftp) = self.sftp() {
            match sftp.symlink_metadata(path).await {
                Ok(_) => return Ok(true),
                Err(SftpError::Status(status)) if status.status_code == StatusCode::NoSuchFile => return Ok(false),
                Err(e) if !self.shell => return Err(FilesError(e.to_string())),
                Err(_) => {}
            }
        }
        let path = shell_quote(path);
        match self.said(&format!("test -e {path} || test -L {path}")).await? {
            (0, _) => Ok(true),
            (1, _) => Ok(false),
            (status, output) => Err(FilesError(reason(&output).unwrap_or_else(|| format!("The command ended with status {status}")))),
        }
    }

    /// An empty file at `path`, where there is nothing yet.
    pub async fn create_file(&self, path: &str) -> Result<(), FilesError> {
        // `set -C`: the shell does not write over what is there.
        let command = format!("set -C; : > {}", shell_quote(path));
        let Some(sftp) = self.sftp() else { return self.do_in_shell(&command).await };
        let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let made = match sftp.open_with_flags(path, flags).await {
            Ok(mut file) => file.shutdown().await.map_err(SftpError::from),
            Err(e) => Err(e),
        };
        self.or_shell(made, &command).await
    }

    pub async fn create_dir(&self, path: &str) -> Result<(), FilesError> {
        let command = format!("mkdir -- {}", shell_quote(path));
        match self.sftp() {
            Some(sftp) => self.or_shell(sftp.create_dir(path).await, &command).await,
            None => self.do_in_shell(&command).await,
        }
    }

    pub async fn rename(&self, from: &str, to: &str) -> Result<(), FilesError> {
        let command = format!("mv -- {} {}", shell_quote(from), shell_quote(to));
        match self.sftp() {
            Some(sftp) => self.or_shell(sftp.rename(from, to).await, &command).await,
            None => self.do_in_shell(&command).await,
        }
    }

    /// Removes `path`; `is_dir` is what the listing showed, so that a link
    /// to a folder goes alone.
    pub async fn delete(&self, path: &str, is_dir: bool) -> Result<(), FilesError> {
        if path.trim_matches('/').is_empty() {
            return Err(FilesError(format!("The root folder cannot be deleted: {path}")));
        }
        if is_dir {
            if self.shell {
                return self.do_in_shell(&format!("rm -r -- {}", shell_quote(path))).await;
            }
            let Some(sftp) = self.sftp() else {
                return Err(FilesError(format!("{} has neither a shell nor SFTP", self.host())));
            };
            return remove_tree(sftp, path).await;
        }
        // No `-f`: a path the shell does not have is a failure, not a success.
        let command = format!("rm -- {}", shell_quote(path));
        match self.sftp() {
            Some(sftp) => self.or_shell(sftp.remove_file(path).await, &command).await,
            None => self.do_in_shell(&command).await,
        }
    }
}

/// A folder and what it holds, over SFTP alone. A link in it is removed,
/// not entered: a listing says what a link is, not what it leads to.
async fn remove_tree(sftp: &SftpSession, root: &str) -> Result<(), FilesError> {
    let failed = |path: &str, e: SftpError| FilesError(format!("Cannot delete {path}: {e}"));
    // The row may be older than what is there now.
    let now = sftp.symlink_metadata(root).await.map_err(|e| failed(root, e))?;
    if now.file_type().is_symlink() {
        return sftp.remove_file(root).await.map_err(|e| failed(root, e));
    }
    // A folder is met twice: to be emptied, and then to be removed.
    let mut stack = vec![(root.to_string(), false)];
    while let Some((path, emptied)) = stack.pop() {
        if emptied {
            sftp.remove_dir(path.as_str()).await.map_err(|e| failed(&path, e))?;
            continue;
        }
        let entries = sftp.read_dir(path.as_str()).await.map_err(|e| failed(&path, e))?;
        stack.push((path.clone(), true));
        for entry in entries {
            let child = remote_child(&path, &entry.file_name());
            if entry.file_type().is_dir() {
                stack.push((child, false));
            } else {
                sftp.remove_file(child.as_str()).await.map_err(|e| failed(&child, e))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_says_how_it_ended() {
        assert_eq!(marked("mkdir -- '/a'"), "{ mkdir -- '/a'; } 2>&1; echo \"__NEXUS_RC__$?\"");
    }

    #[test]
    fn a_reason_loses_the_name_of_its_command() {
        assert_eq!(reason("\n rm: cannot remove '/x': Permission denied\nmore"), Some("cannot remove '/x': Permission denied".into()));
        assert_eq!(reason("Read-only file system"), Some("Read-only file system".into()));
        assert_eq!(reason("  \n"), None);
    }
}
