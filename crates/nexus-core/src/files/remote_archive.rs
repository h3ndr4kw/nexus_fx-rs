//! Compress and extract on a node: the tool runs there, with `v` so that it
//! says an entry a line, and what it says is read as it arrives. The command
//! ends by saying how it ended (the status of the channel is not asked: tmsh's
//! `run util bash` does not pass it on).

use std::collections::VecDeque;
use std::time::Duration;

use russh::ChannelMsg;

use super::RemoteLink;
use crate::files::archive::{
    ArchiveFormat, ArchiveKind, Progress, ProgressTracker, RemoteStats, TAR_CHECKPOINT_MARKER, TAR_RECORD_BYTES, compress_command, compress_tool,
    describe_failure, extract_command, extract_tool, parse_stats, stats_command, tar_checkpoint_records,
};
use crate::files::local::FilesError;
use crate::files::transfer::engine::part_name;

/// How long the node has to close a channel whose output has ended.
const CLOSE_GRACE: Duration = Duration::from_secs(5);
/// Lines kept for the error text.
const TAIL: usize = 40;

/// `command` in a subshell, so that an `exit` in it ends only it, with its
/// errors among its output and its status at the end, on a line of its own
/// that starts with `marker`. The marker is made for the run: a file called
/// `__NEXUS_RC__0` cannot say that the command ended.
pub(crate) fn in_subshell(command: &str, marker: &str) -> String {
    format!("( {command} ) 2>&1; rc=$?; echo; echo \"{marker}$rc\"")
}

fn new_marker() -> String {
    format!("__NEXUS_RC_{:016x}__", rand::random::<u64>())
}

impl RemoteLink {
    /// How many entries and bytes `names` hold; nothing when the node does
    /// not say (it only costs the detail of the progress).
    async fn archive_stats(&self, dir: &str, names: &[String], probe_checkpoint: bool) -> RemoteStats {
        match self.run(&in_subshell(&stats_command(dir, names, probe_checkpoint), &new_marker())).await {
            Ok(out) => parse_stats(&out.stdout),
            Err(_) => RemoteStats::default(),
        }
    }

    /// Runs `command` and gives every line it prints to `on_line` as it
    /// arrives; a status that is not 0, or none, is the error.
    async fn stream(&self, command: &str, tool: &str, on_line: &mut (dyn FnMut(&str) + Send)) -> Result<(), FilesError> {
        if !self.shell {
            return Err(FilesError::new("This node gives no shell, so it cannot make or open archives."));
        }
        let marker = new_marker();
        let command = self.for_shell(&in_subshell(command, &marker)).await?;
        let mut channel = self.client.open_exec(&command).await.map_err(FilesError)?;
        let (mut bytes, mut tail, mut status, mut ended, mut closed) = (Vec::new(), VecDeque::<String>::new(), None, false, false);
        let mut handle = |line: &str, tail: &mut VecDeque<String>, status: &mut Option<u32>, marked: &mut bool| {
            if line.is_empty() {
                // The line that keeps the marker on a line of its own.
            } else if let Some(code) = line.strip_prefix(marker.as_str()).and_then(|rest| rest.trim().parse::<u32>().ok()) {
                *status = Some(code);
                *marked = true;
            } else if line.contains(TAR_CHECKPOINT_MARKER) {
                on_line(line);
            } else {
                tail.push_back(line.to_string());
                on_line(line);
            }
            if tail.len() > TAIL {
                tail.pop_front();
            }
        };
        let mut marked = false;
        loop {
            let message = if ended {
                // The output is whole; the close is a courtesy.
                match tokio::time::timeout(CLOSE_GRACE, channel.wait()).await {
                    Ok(message) => message,
                    Err(_) => break,
                }
            } else {
                channel.wait().await
            };
            match message {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    bytes.extend_from_slice(&data);
                    while let Some(end) = bytes.iter().position(|b| *b == b'\n') {
                        let line: Vec<u8> = bytes.drain(..=end).collect();
                        let line = String::from_utf8_lossy(&line[..line.len() - 1]).trim_end_matches('\r').to_string();
                        handle(&line, &mut tail, &mut status, &mut marked);
                    }
                }
                Some(ChannelMsg::Failure) => return Err(FilesError(format!("{} refused to run the command", self.host()))),
                Some(ChannelMsg::Eof) => ended = true,
                Some(ChannelMsg::Close) | None => {
                    closed = true;
                    break;
                }
                Some(_) => {}
            }
        }
        let _ = closed;
        if !bytes.is_empty() {
            let line = String::from_utf8_lossy(&bytes).trim_end_matches('\r').to_string();
            handle(&line, &mut tail, &mut status, &mut marked);
        }
        let _ = channel.close().await;
        let lines: Vec<&str> = tail.iter().map(String::as_str).collect();
        let last = |n: usize| lines[lines.len().saturating_sub(n)..].join("\n");
        if !marked {
            let said = last(6);
            return Err(FilesError(if said.is_empty() {
                "The command did not finish.".to_string()
            } else {
                format!("The command did not finish: {said}")
            }));
        }
        if status != Some(0) {
            return Err(FilesError(describe_failure(status, &last(6), tool)));
        }
        Ok(())
    }

    /// Archives `names` of `dir` as `archive_name` in `dir`. The archive
    /// appears under its name only when the tool has ended with 0.
    pub async fn compress(
        &self,
        dir: &str,
        names: &[String],
        archive_name: &str,
        format: ArchiveFormat,
        on_progress: &mut (dyn FnMut(Progress) + Send),
    ) -> Result<(), FilesError> {
        let stats = self.archive_stats(dir, names, format == ArchiveFormat::TarGz).await;
        // Bytes are counted from tar's checkpoints (GNU tar, tar.gz only).
        let records = match (stats.tar_checkpoint, stats.bytes) {
            (true, Some(bytes)) if format == ArchiveFormat::TarGz => Some(tar_checkpoint_records(bytes)),
            _ => None,
        };
        let command = compress_command(dir, names, archive_name, &part_name(archive_name), format, true, records);
        let mut tracker = ProgressTracker::new(&mut *on_progress)
            .entries_total(stats.entries)
            .bytes_total(records.and(stats.bytes))
            .checkpoints(records.map_or(0, |r| r * TAR_RECORD_BYTES));
        tracker.start();
        self.stream(&command, compress_tool(format), &mut |line| tracker.add_line(line)).await?;
        tracker.finish();
        Ok(())
    }

    /// Unpacks `archive_path` into the new folder `dest_dir`.
    pub async fn extract(
        &self,
        archive_path: &str,
        dest_dir: &str,
        kind: ArchiveKind,
        on_progress: &mut (dyn FnMut(Progress) + Send),
    ) -> Result<(), FilesError> {
        let command = extract_command(archive_path, dest_dir, kind, true);
        let mut tracker = ProgressTracker::new(&mut *on_progress);
        tracker.start();
        self.stream(&command, extract_tool(kind), &mut |line| tracker.add_line(line)).await?;
        tracker.finish();
        Ok(())
    }
}
