//! Whole files of a node, held in memory: read, written back, and joined by
//! the node itself. They are for text a person looks at, so the caller has
//! kept the size within a limit.
//!
//! Nothing is believed by its status alone: what was written is measured
//! before it takes the place of what was there.

use super::RemoteLink;
use super::io::Flow;
use crate::files::local::FilesError;
use crate::files::shell::shell_quote;
use crate::files::transfer::control::Control;
use crate::files::transfer::engine::part_name;

/// A sink that refuses what is past its limit.
struct Capped {
    bytes: Vec<u8>,
    limit: usize,
    over: bool,
}

impl tokio::io::AsyncWrite for Capped {
    fn poll_write(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<std::io::Result<usize>> {
        if self.bytes.len() + buf.len() > self.limit {
            self.over = true;
            return std::task::Poll::Ready(Err(std::io::Error::other("over the limit")));
        }
        self.bytes.extend_from_slice(buf);
        std::task::Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
}

impl RemoteLink {
    /// The file `path`, `size` bytes long as `seen` said, all of it.
    pub async fn read_all(&self, path: &str, size: u64) -> Result<Vec<u8>, FilesError> {
        let control = Control::new(|| {});
        let mut moved = |_: u64| {};
        let mut flow = Flow { control: &control, moved: &mut moved };
        let mut bytes = Vec::with_capacity(size as usize);
        let got = self.download(path, size, &mut bytes, &mut flow).await?;
        if got != size || bytes.len() as u64 != size {
            return Err(FilesError(format!("Transfer incomplete: {path} gave {} of {size} bytes.", bytes.len())));
        }
        Ok(bytes)
    }

    /// The file `path` as `read_all` gives it, but at most `limit` bytes of
    /// it are ever held: `None` when it has more (a file that grew since
    /// `seen`, or a device that never ends).
    pub async fn read_limited(&self, path: &str, size: u64, limit: u64) -> Result<Option<Vec<u8>>, FilesError> {
        let control = Control::new(|| {});
        let mut moved = |_: u64| {};
        let mut flow = Flow { control: &control, moved: &mut moved };
        let mut sink = Capped { bytes: Vec::new(), limit: limit as usize, over: false };
        let got = self.download(path, size, &mut sink, &mut flow).await;
        if sink.over {
            return Ok(None);
        }
        let got = got?;
        if got != size || sink.bytes.len() as u64 != size {
            return Err(FilesError(format!("Transfer incomplete: {path} gave {} of {size} bytes.", sink.bytes.len())));
        }
        Ok(Some(sink.bytes))
    }

    /// `bytes` as the whole content of the file `path`. They are written
    /// beside it first and measured. Where there is a shell they then take
    /// the file's place by being poured into it, so that its mode, owner
    /// and links stay; without one, by a rename.
    pub async fn write_whole(&self, path: &str, bytes: &[u8]) -> Result<(), FilesError> {
        let part = part_name(path);
        let mut wrote_over = false;
        let done = async {
            let control = Control::new(|| {});
            let mut moved = |_: u64| {};
            let mut flow = Flow { control: &control, moved: &mut moved };
            let mut source: &[u8] = bytes;
            self.upload(&part, &mut source, bytes.len() as u64, &mut flow).await?;
            let seen = self.seen(&part).await?;
            if seen.size != bytes.len() as u64 {
                return Err(FilesError(format!("Transfer incomplete: {path} has {} of {} bytes.", seen.size, bytes.len())));
            }
            if self.shell {
                wrote_over = true;
                self.do_in_shell(&format!("cat -- {} > {}", shell_quote(&part), shell_quote(path))).await
            } else {
                self.put_in_place(&part, path).await
            }
        }
        .await;
        // What is left beside the file goes, unless the write over the file
        // failed: then it is the only whole copy of the new text.
        match done {
            Err(error) if wrote_over => {
                Err(FilesError(format!("{error} The new text is kept whole in {part}.")))
            }
            other => {
                let _ = self.delete(&part, false).await;
                other
            }
        }
    }

    /// The files `sources` (each with its size now) one after the other,
    /// one line break between two, as the new file `to`, made by the node
    /// without a byte coming here. A name that is taken is refused.
    pub async fn join_files(&self, sources: &[(String, u64)], to: &str) -> Result<(), FilesError> {
        if !self.shell {
            return Err(FilesError::new("This node gives no shell, so files cannot be merged there."));
        }
        if self.exists(to).await? {
            return Err(crate::files::ops::already_exists(crate::files::transfer::engine::leaf(to, false)));
        }
        let part = part_name(to);
        let chain = sources.iter().map(|(path, _)| format!("cat -- {}", shell_quote(path))).collect::<Vec<_>>().join(" && echo && ");
        let done = async {
            self.do_in_shell(&format!("{{ {chain}; }} > {}", shell_quote(&part))).await?;
            let want = sources.iter().map(|(_, size)| size).sum::<u64>() + sources.len().saturating_sub(1) as u64;
            let got = self.seen(&part).await?.size;
            if got != want {
                return Err(FilesError(format!("Merge incomplete: {to} has {got} of {want} bytes (a file changed while it was read).")));
            }
            let (part, to) = (shell_quote(&part), shell_quote(to));
            self.do_in_shell(&format!("test ! -e {to} && test ! -L {to} && mv -- {part} {to}")).await
        }
        .await;
        if done.is_err() {
            let _ = self.delete(&part, false).await;
        }
        done
    }
}
