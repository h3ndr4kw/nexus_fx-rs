//! The bytes of files on a node: read, written and copied in place. SFTP
//! where there is one; `cat` over a command channel where there is not
//! (a node kept to its shell, tmsh on an F5).
//!
//! Nothing here believes a transfer by itself: the caller compares the
//! size of what arrived with what was sent.

use std::time::Duration;

use base64::Engine;
use russh::ChannelMsg;
use russh_sftp::protocol::OpenFlags;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::ops::reason;
use super::RemoteLink;
use crate::files::local::FilesError;
use crate::files::shell::{self, shell_quote};
use crate::files::transfer::control::{CANCELLED, Control};

/// How long a transfer may go without a byte (`transferIdleTimeout`).
pub const IDLE: Duration = Duration::from_secs(30);
/// How long the node has to close a channel whose output has ended.
const CLOSE_GRACE: Duration = Duration::from_secs(5);
const CHUNK: usize = 256 * 1024;
/// One piece of an upload through commands (tmsh without a working stdin).
const COMMAND_CHUNK: usize = 48 * 1024;
/// The most an upload through commands may be: a command a piece is slow.
const COMMAND_UPLOAD_LIMIT: u64 = 50 * 1024 * 1024;

const DOWNLOAD_STALLED: &str =
    "Download stalled: no data from the node for 30s (connection dropped or access revoked).";
const UPLOAD_STALLED: &str =
    "Upload stalled: no response from the node for 30s (connection dropped or access revoked).";

/// What is at a path of a node, now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    /// A symbolic link; `dir` and `size` are of what it leads to.
    pub link: bool,
    pub dir: bool,
    pub size: u64,
}

/// One name in a folder of a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// A link to a folder, or one that leads nowhere: not followed.
    pub stray_link: bool,
}

/// The bytes of a transfer as they go: counted, held at a pause, stopped
/// by a cancel.
pub struct Flow<'a> {
    pub control: &'a Control,
    pub moved: &'a mut (dyn FnMut(u64) + Send),
}

impl Flow<'_> {
    async fn add(&mut self, bytes: usize) -> Result<(), FilesError> {
        (self.moved)(bytes as u64);
        self.control.checkpoint().await
    }
}

/// `work`, unless the transfer is cancelled or the node is silent for
/// `IDLE` first.
async fn within<T>(control: &Control, stalled: &str, work: impl Future<Output = T>) -> Result<T, FilesError> {
    tokio::select! {
        biased;
        _ = control.cancelled() => Err(FilesError::new(CANCELLED)),
        done = tokio::time::timeout(IDLE, work) => done.map_err(|_| FilesError::new(stalled)),
    }
}

fn io(what: &str, path: &str, error: impl std::fmt::Display) -> FilesError {
    FilesError(format!("{what} {path}: {error}"))
}

/// Copies `from` to `to` piece by piece.
pub(crate) async fn pump(
    from: &mut (dyn AsyncRead + Unpin + Send),
    to: &mut (dyn AsyncWrite + Unpin + Send),
    flow: &mut Flow<'_>,
    stalled: &str,
    path: &str,
) -> Result<u64, FilesError> {
    let mut buffer = vec![0u8; CHUNK];
    let mut total = 0u64;
    loop {
        let read = within(flow.control, stalled, from.read(&mut buffer)).await?.map_err(|e| io("Cannot read", path, e))?;
        if read == 0 {
            return Ok(total);
        }
        within(flow.control, stalled, to.write_all(&buffer[..read])).await?.map_err(|e| io("Cannot write", path, e))?;
        total += read as u64;
        flow.add(read).await?;
    }
}

/// Words a shell says in place of a file it will not give.
fn shell_error_in(head: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(head);
    let lower = text.to_lowercase();
    ["syntax error", "not allowed", "denied", "not authorized", "permission", "no such file"]
        .iter()
        .any(|word| lower.contains(word))
        .then(|| text.trim().lines().next().unwrap_or("").to_string())
}

impl RemoteLink {
    /// `command` as this node's login shell takes it.
    pub(super) async fn for_shell(&self, command: &str) -> Result<String, FilesError> {
        if !self.is_tmsh() {
            return Ok(command.to_string());
        }
        self.bash_allowed().await?;
        Ok(shell::tmsh_wrap(command))
    }

    /// What is at `path`: asked now, not taken from a listing.
    pub async fn seen(&self, path: &str) -> Result<Seen, FilesError> {
        if let Some(sftp) = self.sftp()
            && let Ok(own) = sftp.symlink_metadata(path).await
        {
            if !own.file_type().is_symlink() {
                return Ok(Seen { link: false, dir: own.is_dir(), size: own.size.unwrap_or(0) });
            }
            return Ok(match sftp.metadata(path).await {
                Ok(led) => Seen { link: true, dir: led.is_dir(), size: led.size.unwrap_or(0) },
                Err(_) => Seen { link: true, dir: false, size: 0 },
            });
        }
        if !self.shell {
            return Err(FilesError(format!("Cannot read {path}")));
        }
        let q = shell_quote(path);
        let command = format!(
            "if test -L {q}; then echo L; fi; if test -d {q}; then echo D; elif test -e {q}; then wc -c < {q}; else echo G; fi"
        );
        let (status, said) = self.said(&command).await?;
        let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let link = lines.contains(&"L");
        let size = lines.iter().find_map(|l| l.parse::<u64>().ok());
        match (status, lines.contains(&"D"), size) {
            (0, true, _) => Ok(Seen { link, dir: true, size: 0 }),
            (0, false, Some(size)) => Ok(Seen { link, dir: false, size }),
            // A link that leads nowhere.
            (0, false, None) if link => Ok(Seen { link, dir: false, size: 0 }),
            (0, false, None) if lines.contains(&"G") => Err(FilesError(format!("{path}: No such file or directory"))),
            _ => Err(FilesError(reason(&said).unwrap_or_else(|| format!("Cannot read {path}")))),
        }
    }

    /// What the folder `dir` holds, with what each link leads to.
    pub async fn children(&self, dir: &str) -> Result<Vec<Child>, FilesError> {
        if let Some(sftp) = self.sftp()
            && let Ok(read) = sftp.read_dir(dir).await
        {
            let mut children = Vec::new();
            for item in read {
                let (name, kind, meta) = (item.file_name(), item.file_type(), item.metadata());
                if !kind.is_symlink() {
                    children.push(Child { name, dir: kind.is_dir(), size: meta.size.unwrap_or(0), stray_link: false });
                    continue;
                }
                let path = crate::files::local::remote_child(dir, &name);
                children.push(match sftp.metadata(path).await {
                    Ok(led) if !led.is_dir() => Child { name, dir: false, size: led.size.unwrap_or(0), stray_link: false },
                    _ => Child { name, dir: false, size: 0, stray_link: true },
                });
            }
            return Ok(children);
        }
        let mut children = Vec::new();
        for entry in self.list(dir).await? {
            if entry.is_parent() {
                continue;
            }
            let name = entry.path.rsplit('/').next().unwrap_or(&entry.path).to_string();
            // `ls` shows a link as `name -> target`: more than its name.
            if entry.name == name {
                children.push(Child { name, dir: entry.is_dir, size: entry.size, stray_link: false });
                continue;
            }
            children.push(match self.seen(&entry.path).await {
                Ok(Seen { dir: false, size, .. }) => Child { name, dir: false, size, stray_link: false },
                _ => Child { name, dir: false, size: 0, stray_link: true },
            });
        }
        Ok(children)
    }

    /// The bytes a folder and all in it take, where `du` can say.
    pub async fn disk_use(&self, path: &str) -> Option<u64> {
        if !self.shell {
            return None;
        }
        let (status, said) = self.said(&format!("du -sb -- {}", shell_quote(path))).await.ok()?;
        (status == 0).then(|| said.lines().last()?.split_whitespace().next()?.parse().ok()).flatten()
    }

    /// Makes the folder `path` unless it is there.
    pub async fn ensure_dir(&self, path: &str) -> Result<(), FilesError> {
        let command = format!("mkdir -p -- {}", shell_quote(path));
        let Some(sftp) = self.sftp() else { return self.do_in_shell(&command).await };
        match sftp.create_dir(path).await {
            Ok(()) => Ok(()),
            Err(_) if sftp.metadata(path).await.is_ok_and(|m| m.is_dir()) => Ok(()),
            Err(e) => self.or_shell(Err(e), &command).await,
        }
    }

    /// `from` under the name `to`, in place of a file that is there.
    pub async fn put_in_place(&self, from: &str, to: &str) -> Result<(), FilesError> {
        let command = format!("mv -f -- {} {}", shell_quote(from), shell_quote(to));
        let Some(sftp) = self.sftp() else { return self.do_in_shell(&command).await };
        if sftp.rename(from, to).await.is_ok() {
            return Ok(());
        }
        // SFTP's rename does not replace.
        let _ = sftp.remove_file(to).await;
        self.or_shell(sftp.rename(from, to).await, &command).await
    }

    /// A copy of `from`, with all it holds, at `to`, made by the node.
    /// Links are copied as links.
    pub async fn copy_in_place(&self, from: &str, to: &str) -> Result<(), FilesError> {
        self.do_in_shell(&format!("cp -RP -- {} {}", shell_quote(from), shell_quote(to))).await
    }

    /// Whether the node can copy in place: it needs a shell.
    pub fn copies_in_place(&self) -> bool {
        self.shell
    }

    /// Reads the file `path` into `sink`; the number of bytes read.
    /// `expected` is its size as `seen` gave it.
    pub async fn download(
        &self,
        path: &str,
        expected: u64,
        sink: &mut (dyn AsyncWrite + Unpin + Send),
        flow: &mut Flow<'_>,
    ) -> Result<u64, FilesError> {
        if let Some(sftp) = self.sftp() {
            match within(flow.control, DOWNLOAD_STALLED, sftp.open(path)).await? {
                Ok(mut file) => {
                    let read = pump(&mut file, sink, flow, DOWNLOAD_STALLED, path).await;
                    let _ = file.shutdown().await;
                    return read;
                }
                Err(e) if !self.shell => return Err(io("Cannot open", path, e)),
                // A server whose SFTP is fenced in: the shell is asked.
                Err(_) => {}
            }
        }
        let command = self.for_shell(&format!("cat -- {}", shell_quote(path))).await?;
        let mut channel = self.client.open_exec(&command).await.map_err(FilesError)?;
        let read = self.read_command(&mut channel, path, expected, sink, flow).await;
        let _ = channel.close().await;
        read
    }

    async fn read_command(
        &self,
        channel: &mut russh::Channel<russh::client::Msg>,
        path: &str,
        expected: u64,
        sink: &mut (dyn AsyncWrite + Unpin + Send),
        flow: &mut Flow<'_>,
    ) -> Result<u64, FilesError> {
        let (mut total, mut status, mut ended) = (0u64, None, false);
        let (mut head, mut errors) = (Vec::new(), Vec::new());
        loop {
            let message = if ended {
                // The output is whole; the close is a courtesy.
                match tokio::time::timeout(CLOSE_GRACE, channel.wait()).await {
                    Ok(message) => message,
                    Err(_) => break,
                }
            } else {
                within(flow.control, DOWNLOAD_STALLED, channel.wait()).await?
            };
            match message {
                Some(ChannelMsg::Data { data }) => {
                    if head.len() < 4096 {
                        head.extend_from_slice(&data[..data.len().min(4096 - head.len())]);
                    }
                    within(flow.control, DOWNLOAD_STALLED, sink.write_all(&data))
                        .await?
                        .map_err(|e| io("Cannot write", path, e))?;
                    total += data.len() as u64;
                    flow.add(data.len()).await?;
                }
                Some(ChannelMsg::ExtendedData { data, .. }) => {
                    if errors.len() < 4096 {
                        errors.extend_from_slice(&data);
                    }
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                Some(ChannelMsg::Failure) => return Err(FilesError(format!("{} refused to run the command", self.host()))),
                Some(ChannelMsg::Eof) => ended = true,
                Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
        let said = reason(&String::from_utf8_lossy(&errors)).or_else(|| if total < 4096 { shell_error_in(&head) } else { None });
        if total != expected {
            let detail = said.map(|s| format!(": {s}")).unwrap_or_default();
            return Err(FilesError(format!(
                "Download incomplete: received {total} of {expected} bytes for {path} (connection dropped or access revoked){detail}"
            )));
        }
        // tmsh does not pass bash's status on.
        if let Some(code) = status.filter(|code| *code != 0 && !self.is_tmsh()) {
            return Err(FilesError(format!("Download of {path} failed (exit code {code}): {}", said.as_deref().unwrap_or("no data"))));
        }
        Ok(total)
    }

    /// Writes `source`, `size` bytes long, as the file `path`, in place
    /// of what is there.
    pub async fn upload(
        &self,
        path: &str,
        source: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        flow: &mut Flow<'_>,
    ) -> Result<(), FilesError> {
        if let Some(sftp) = self.sftp() {
            let flags = OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE;
            match within(flow.control, UPLOAD_STALLED, sftp.open_with_flags(path, flags)).await? {
                Ok(mut file) => {
                    let written = pump(source, &mut file, flow, UPLOAD_STALLED, path).await;
                    let closed = within(flow.control, UPLOAD_STALLED, file.shutdown()).await;
                    written?;
                    return closed?.map_err(|e| io("Cannot write", path, e));
                }
                Err(e) if !self.shell => return Err(io("Cannot create", path, e)),
                Err(_) => {}
            }
        }
        if self.is_tmsh() && !self.stdin_reaches_bash().await? {
            return self.upload_by_commands(path, source, size, flow).await;
        }
        let q = shell_quote(path);
        // Through tmsh the channel's input is bash's descriptor 3.
        let command = if self.is_tmsh() { shell::tmsh_wrap_stdin(&format!("cat <&3 > {q}")) } else { format!("cat > {q}") };
        let mut channel = self.client.open_exec(&command).await.map_err(FilesError)?;
        let written = self.write_command(&mut channel, path, source, flow).await;
        let _ = channel.close().await;
        written
    }

    async fn write_command(
        &self,
        channel: &mut russh::Channel<russh::client::Msg>,
        path: &str,
        source: &mut (dyn AsyncRead + Unpin + Send),
        flow: &mut Flow<'_>,
    ) -> Result<(), FilesError> {
        let sent = |e: russh::Error| FilesError(format!("Cannot send to {}: {e}", self.host()));
        let mut buffer = vec![0u8; CHUNK];
        loop {
            let read = within(flow.control, UPLOAD_STALLED, source.read(&mut buffer)).await?.map_err(|e| io("Cannot read", path, e))?;
            if read == 0 {
                break;
            }
            within(flow.control, UPLOAD_STALLED, channel.data(&buffer[..read])).await?.map_err(sent)?;
            flow.add(read).await?;
        }
        within(flow.control, UPLOAD_STALLED, channel.eof()).await?.map_err(sent)?;
        let (mut status, mut said) = (None, Vec::new());
        loop {
            match within(flow.control, UPLOAD_STALLED, channel.wait()).await? {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    if said.len() < 4096 {
                        said.extend_from_slice(&data);
                    }
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                Some(ChannelMsg::Failure) => return Err(FilesError(format!("{} refused to run the command", self.host()))),
                Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
        let said = String::from_utf8_lossy(&said).into_owned();
        if shell::tmsh_refused(&said) && self.is_tmsh() {
            return Err(FilesError(shell::tmsh_rejected(&said)));
        }
        match status {
            Some(code) if code != 0 && !self.is_tmsh() => Err(FilesError(
                reason(&said).unwrap_or_else(|| format!("Upload to {path} failed (exit code {code})")),
            )),
            _ => Ok(()),
        }
    }

    /// Whether what is sent to a command through tmsh arrives at bash.
    /// Asked once, with five bytes that are written nowhere.
    async fn stdin_reaches_bash(&self) -> Result<bool, FilesError> {
        self.bash_allowed().await?;
        let reaches = self
            .stdin
            .get_or_try_init(|| async {
                let command = shell::tmsh_wrap_stdin("cat <&3 | wc -c");
                let channel = self.client.open_exec(&command).await.map_err(FilesError)?;
                let probe = async {
                    let mut channel = channel;
                    channel.data(&b"12345"[..]).await.ok()?;
                    channel.eof().await.ok()?;
                    let mut out = Vec::new();
                    while let Some(message) = channel.wait().await {
                        match message {
                            ChannelMsg::Data { data } => out.extend_from_slice(&data),
                            ChannelMsg::Close => break,
                            _ => {}
                        }
                    }
                    let _ = channel.close().await;
                    Some(String::from_utf8_lossy(&out).trim() == "5")
                };
                // No answer is a no: the slow road still works.
                Ok::<bool, FilesError>(tokio::time::timeout(Duration::from_secs(15), probe).await.ok().flatten().unwrap_or(false))
            })
            .await?;
        Ok(*reaches)
    }

    /// The file a command a piece, in base64 (Dart's road through tmsh).
    async fn upload_by_commands(
        &self,
        path: &str,
        source: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        flow: &mut Flow<'_>,
    ) -> Result<(), FilesError> {
        if size > COMMAND_UPLOAD_LIMIT {
            return Err(FilesError(format!(
                "File size ({:.1} MB) exceeds the tmsh shell upload limit (50 MB). SFTP or a bash login shell is required for larger uploads.",
                size as f64 / (1024.0 * 1024.0)
            )));
        }
        let q = shell_quote(path);
        let mut buffer = vec![0u8; COMMAND_CHUNK];
        let mut first = true;
        loop {
            // A piece is filled before it goes: the node appends them.
            let mut filled = 0;
            while filled < buffer.len() {
                let read = within(flow.control, UPLOAD_STALLED, source.read(&mut buffer[filled..]))
                    .await?
                    .map_err(|e| io("Cannot read", path, e))?;
                if read == 0 {
                    break;
                }
                filled += read;
            }
            if filled == 0 && !first {
                return Ok(());
            }
            let encoded = base64::engine::general_purpose::STANDARD.encode(&buffer[..filled]);
            let command = format!("echo {encoded} | base64 -d {} {q}", if first { ">" } else { ">>" });
            within(flow.control, UPLOAD_STALLED, self.do_in_shell(&command)).await??;
            first = false;
            flow.add(filled).await?;
            if filled < buffer.len() {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_shell_are_known_from_a_file() {
        assert_eq!(shell_error_in(b"cat: /x: Permission denied\n").as_deref(), Some("cat: /x: Permission denied"));
        assert_eq!(shell_error_in(b"Syntax Error: \"bash\" is not allowed\nmore").as_deref(), Some("Syntax Error: \"bash\" is not allowed"));
        assert_eq!(shell_error_in(b"\x7fELF\x02\x01"), None);
    }
}
