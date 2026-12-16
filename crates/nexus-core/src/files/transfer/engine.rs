//! Carrying one item from one place to another: this computer or a node
//! on either side (`FileExplorerService` 439-545 and 750-1225, and the
//! roads of `TransferManager._defaultRunner`).
//!
//! A file is written under another name and takes its own only once it
//! is whole, so that what bears a name is never half a file.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::AsyncWriteExt;

use crate::files::local::{FilesError, remote_child};
use crate::files::ops::local_delete;
use crate::files::remote::{Child, Flow, IDLE, RemoteLink, Seen, pump};
use crate::files::transfer::control::{CANCELLED, Control};

/// What the name of a file ends with while it is written.
pub const PART: &str = ".nexus-part";

static PARTS: AtomicU64 = AtomicU64::new(0);

/// The name the unfinished copy of `to` goes by. No other file, and no other
/// copy under way, has it: a file that really is called `a.nexus-part` is
/// not touched.
pub(crate) fn part_name(to: &str) -> String {
    let n = PARTS.fetch_add(1, Ordering::Relaxed);
    format!("{to}.{}-{n}{PART}", std::process::id())
}

/// Fails when something is at `to` now: a copy that was to find the name
/// free does not write over what came in the meantime.
async fn ensure_free(dst: &End, to: &str, control: &Control) -> Result<(), FilesError> {
    control.check()?;
    match tokio::time::timeout(IDLE, dst.seen(to)).await {
        Ok(Ok(_)) => Err(FilesError(format!("'{}' already exists (it appeared while the copy ran).", leaf(to, dst.is_local())))),
        _ => Ok(()),
    }
}
/// How long a removal may take.
const REMOVAL: Duration = Duration::from_secs(600);
/// How often a copy made by the node is looked at.
const LOOK: Duration = Duration::from_millis(800);

/// One side of a transfer.
#[derive(Clone)]
pub(crate) enum End {
    Local,
    Node(Arc<RemoteLink>),
}

/// A file below the item carried, by the names that lead to it.
struct Leaf {
    rel: Vec<String>,
    size: u64,
}

#[derive(Default)]
struct Tree {
    /// Folders, each after the one it is in.
    dirs: Vec<Vec<String>>,
    files: Vec<Leaf>,
    links: usize,
    unnamed: usize,
    total: u64,
}

/// What was left behind of an item that was carried.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Carried {
    /// The item itself is a link to a folder: nothing was carried.
    pub link_itself: bool,
    /// Links to folders, and links that lead nowhere, not followed.
    pub links: usize,
    /// Names this computer cannot give a file.
    pub unnamed: usize,
    /// A move that kept its source, because not all of it arrived.
    pub kept: bool,
}

pub(crate) struct Plan<'a> {
    pub src: &'a End,
    pub dst: &'a End,
    /// Both ends are one place.
    pub same: bool,
    pub from: &'a str,
    pub to: &'a str,
    pub is_move: bool,
    /// Something is at `to` and is to go: whether it is a folder.
    pub replace: Option<bool>,
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, FilesError> + Send + 'static) -> Result<T, FilesError> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|_| Err(FilesError::new("The operation was stopped")))
}

/// `work`, unless the transfer is cancelled or `limit` passes first.
async fn guard<T>(control: &Control, limit: Duration, work: impl Future<Output = Result<T, FilesError>>) -> Result<T, FilesError> {
    tokio::select! {
        biased;
        _ = control.cancelled() => Err(FilesError::new(CANCELLED)),
        done = tokio::time::timeout(limit, work) => {
            done.unwrap_or_else(|_| Err(FilesError(format!("No answer for {} s (connection dropped or access revoked).", limit.as_secs()))))
        }
    }
}

/// Whether Windows can give a file this name.
pub(crate) fn windows_name(name: &str) -> bool {
    const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    if name.is_empty() || name.ends_with(['.', ' ']) {
        return false;
    }
    if name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']) || name.contains(|c: char| c < ' ') {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.len() == 4
        && stem.ends_with(|c: char| c.is_ascii_digit() && c != '0');
    !DEVICES.contains(&stem.as_str()) && !numbered
}

/// The name at the end of `path`.
pub(crate) fn leaf(path: &str, local: bool) -> &str {
    let trimmed = if local { path.trim_end_matches(['/', '\\']) } else { path.trim_end_matches('/') };
    let name = if local { trimmed.rsplit(['/', '\\']).next() } else { trimmed.rsplit('/').next() };
    name.unwrap_or(path)
}

fn local_seen(path: &str) -> Result<Seen, FilesError> {
    let own = std::fs::symlink_metadata(path).map_err(|e| FilesError(format!("Cannot read {path}: {e}")))?;
    if !own.file_type().is_symlink() {
        return Ok(Seen { link: false, dir: own.is_dir(), size: own.len() });
    }
    Ok(match std::fs::metadata(path) {
        Ok(led) => Seen { link: true, dir: led.is_dir(), size: led.len() },
        Err(_) => Seen { link: true, dir: false, size: 0 },
    })
}

fn local_children(dir: &str) -> Result<Vec<Child>, FilesError> {
    let read = std::fs::read_dir(dir).map_err(|e| FilesError(format!("Cannot open {dir}: {e}")))?;
    let mut children = Vec::new();
    for item in read {
        let item = item.map_err(|e| FilesError(format!("Cannot read {dir}: {e}")))?;
        let name = item.file_name().to_string_lossy().into_owned();
        let seen = local_seen(&item.path().to_string_lossy());
        children.push(match seen {
            Ok(Seen { link: true, dir: true, .. }) | Err(_) => Child { name, dir: false, size: 0, stray_link: true },
            Ok(Seen { link: true, size, .. }) if std::fs::metadata(item.path()).is_ok() => Child { name, dir: false, size, stray_link: false },
            Ok(Seen { link: true, .. }) => Child { name, dir: false, size: 0, stray_link: true },
            Ok(seen) => Child { name, dir: seen.dir, size: seen.size, stray_link: false },
        });
    }
    Ok(children)
}

impl End {
    pub(crate) fn is_local(&self) -> bool {
        matches!(self, End::Local)
    }

    /// The path of `name` in `dir`.
    pub(crate) fn child(&self, dir: &str, name: &str) -> String {
        match self {
            End::Local => Path::new(dir).join(name).to_string_lossy().into_owned(),
            End::Node(_) => {
                let dir = if dir.len() > 1 { dir.trim_end_matches('/') } else { dir };
                remote_child(if dir.is_empty() { "/" } else { dir }, name)
            }
        }
    }

    fn nested(&self, root: &str, rel: &[String]) -> String {
        rel.iter().fold(root.to_string(), |path, name| self.child(&path, name))
    }

    async fn seen(&self, path: &str) -> Result<Seen, FilesError> {
        match self {
            End::Local => {
                let path = path.to_string();
                blocking(move || local_seen(&path)).await
            }
            End::Node(link) => link.seen(path).await,
        }
    }

    async fn children(&self, dir: &str) -> Result<Vec<Child>, FilesError> {
        match self {
            End::Local => {
                let dir = dir.to_string();
                blocking(move || local_children(&dir)).await
            }
            End::Node(link) => link.children(dir).await,
        }
    }

    /// The names in `dir` and whether each is a folder.
    pub(crate) async fn names(&self, dir: &str) -> Result<Vec<(String, bool)>, FilesError> {
        match self {
            End::Local => {
                let dir = dir.to_string();
                blocking(move || {
                    let read = std::fs::read_dir(&dir).map_err(|e| FilesError(format!("Cannot open {dir}: {e}")))?;
                    Ok(read
                        .flatten()
                        .map(|item| (item.file_name().to_string_lossy().into_owned(), item.file_type().is_ok_and(|t| t.is_dir())))
                        .collect())
                })
                .await
            }
            End::Node(link) => Ok(link
                .list(dir)
                .await?
                .into_iter()
                .filter(|entry| !entry.is_parent())
                .map(|entry| (leaf(&entry.path, false).to_string(), entry.is_dir))
                .collect()),
        }
    }

    async fn ensure_dir(&self, path: &str) -> Result<(), FilesError> {
        match self {
            End::Local => {
                let path = path.to_string();
                blocking(move || std::fs::create_dir_all(&path).map_err(|e| FilesError(format!("Cannot create {path}: {e}")))).await
            }
            End::Node(link) => link.ensure_dir(path).await,
        }
    }

    pub(crate) async fn remove(&self, path: &str, is_dir: bool) -> Result<(), FilesError> {
        match self {
            End::Local => {
                let path = path.to_string();
                blocking(move || local_delete(&path)).await
            }
            End::Node(link) => link.delete(path, is_dir).await,
        }
    }

    /// `from` under the name `to`; a file that is there gives way.
    async fn put_in_place(&self, from: &str, to: &str) -> Result<(), FilesError> {
        match self {
            End::Local => self.rename(from, to).await,
            End::Node(link) => link.put_in_place(from, to).await,
        }
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), FilesError> {
        match self {
            End::Local => {
                let (from, to) = (from.to_string(), to.to_string());
                blocking(move || std::fs::rename(&from, &to).map_err(|e| FilesError(format!("Cannot move {from}: {e}")))).await
            }
            End::Node(link) => link.rename(from, to).await,
        }
    }

    /// The folders and files below `root`.
    async fn walk(&self, root: &str, for_windows: bool, control: &Control) -> Result<Tree, FilesError> {
        let mut tree = Tree::default();
        let mut pending = vec![Vec::new()];
        while let Some(rel) = pending.pop() {
            let children = guard(control, IDLE, self.children(&self.nested(root, &rel))).await?;
            let mut folded: HashSet<String> = HashSet::new();
            for child in children {
                if child.stray_link {
                    tree.links += 1;
                    continue;
                }
                if for_windows && !windows_name(&child.name) {
                    tree.unnamed += 1;
                    continue;
                }
                // `Makefile` and `makefile` are one name here: the second would
                // be written over the first.
                if for_windows && !folded.insert(child.name.to_lowercase()) {
                    tree.unnamed += 1;
                    continue;
                }
                let mut path = rel.clone();
                path.push(child.name);
                if child.dir {
                    tree.dirs.push(path.clone());
                    pending.push(path);
                } else {
                    tree.total += child.size;
                    tree.files.push(Leaf { rel: path, size: child.size });
                }
            }
        }
        Ok(tree)
    }
}

/// The bytes of one file, from `from` to `to`.
async fn stream(src: &End, from: &str, dst: &End, to: &str, size: u64, flow: &mut Flow<'_>) -> Result<(), FilesError> {
    let open = |path: &str, e: std::io::Error| FilesError(format!("Cannot open {path}: {e}"));
    let create = |path: &str, e: std::io::Error| FilesError(format!("Cannot create {path}: {e}"));
    let close = |path: &str, e: std::io::Error| FilesError(format!("Cannot write {path}: {e}"));
    match (src, dst) {
        (End::Local, End::Local) => {
            let mut source = tokio::fs::File::open(from).await.map_err(|e| open(from, e))?;
            let mut sink = tokio::fs::File::create(to).await.map_err(|e| create(to, e))?;
            pump(&mut source, &mut sink, flow, "The disk did not answer for 30s.", from).await?;
            sink.flush().await.map_err(|e| close(to, e))
        }
        (End::Local, End::Node(link)) => {
            let mut source = tokio::fs::File::open(from).await.map_err(|e| open(from, e))?;
            link.upload(to, &mut source, size, flow).await
        }
        (End::Node(link), End::Local) => {
            let mut sink = tokio::fs::File::create(to).await.map_err(|e| create(to, e))?;
            link.download(from, size, &mut sink, flow).await?;
            sink.flush().await.map_err(|e| close(to, e))
        }
        (End::Node(source), End::Node(sink)) => {
            // Straight through: what one node gives the other takes.
            let (writer, reader) = tokio::io::duplex(256 * 1024);
            let control = flow.control;
            let down = async {
                let mut writer = writer;
                let read = source.download(from, size, &mut writer, flow).await;
                if read.is_ok() {
                    let _ = writer.shutdown().await;
                }
                read
            };
            let up = async {
                let mut reader = reader;
                let mut uncounted = |_| {};
                let mut flow = Flow { control, moved: &mut uncounted };
                sink.upload(to, &mut reader, size, &mut flow).await
            };
            let (read, written) = tokio::join!(down, up);
            // Half a file sent on is the reading's failure, not the
            // writing's.
            read?;
            written
        }
    }
}

/// One file to carry.
struct OneFile<'a> {
    src: &'a End,
    from: &'a str,
    dst: &'a End,
    to: &'a str,
    size: u64,
    /// A file is at `to` and was agreed to give way: it does when the new one
    /// is whole. Otherwise the name must still be free at the end.
    overwrite: bool,
}

/// One file, whole or not at all: written beside its name, measured, and
/// then given the name.
async fn copy_file(file: OneFile<'_>, control: &Control, moved: &mut (dyn FnMut(u64) + Send)) -> Result<(), FilesError> {
    let OneFile { src, from, dst, to, size, overwrite } = file;
    let part = part_name(to);
    let mut sent = 0u64;
    let done = async {
        let mut count = |bytes: u64| {
            sent += bytes;
            moved(bytes);
        };
        let mut flow = Flow { control, moved: &mut count };
        stream(src, from, dst, &part, size, &mut flow).await?;
        // What was read must be all the source had; what was written, all that was read.
        if sent != size {
            return Err(FilesError(format!(
                "Transfer incomplete: {from} gave {sent} of {size} bytes (connection dropped or access revoked)."
            )));
        }
        let arrived = guard(control, IDLE, dst.seen(&part)).await?.size;
        if arrived != sent {
            return Err(FilesError(format!(
                "Transfer incomplete: {to} has {arrived} of {sent} bytes (connection dropped or access revoked)."
            )));
        }
        if !overwrite {
            ensure_free(dst, to, control).await?;
        }
        guard(control, IDLE, dst.put_in_place(&part, to)).await
    }
    .await;
    if done.is_err() {
        // Not under the transfer's control: a cancelled one cleans up too.
        let _ = tokio::time::timeout(Duration::from_secs(10), dst.remove(&part, false)).await;
    }
    done
}

/// A copy the node makes of its own file or folder.
async fn copy_in_place(link: &RemoteLink, plan: &Plan<'_>, control: &Control, report: &mut (dyn FnMut(u64, u64) + Send)) -> Result<(), FilesError> {
    let part = part_name(plan.to);
    let total = link.disk_use(plan.from).await.filter(|total| *total > 0);
    if let Some(total) = total {
        report(0, total);
    }
    let copy = link.copy_in_place(plan.from, &part);
    tokio::pin!(copy);
    let mut look = tokio::time::interval(LOOK);
    look.tick().await;
    let copied = loop {
        tokio::select! {
            copied = &mut copy => break copied,
            _ = look.tick() => {
                if control.is_cancelled() {
                    // `cp` on the node cannot be stopped safely.
                    return Err(FilesError::new("Cancelled (the copy may still finish on the node)."));
                }
                if let Some(total) = total
                    && let Some(now) = link.disk_use(&part).await
                {
                    // The last hundredth waits for the command to end.
                    report(now.min(total / 100 * 99), total);
                }
            }
        }
    };
    if let Err(error) = copied {
        let _ = link.delete(&part, true).await;
        return Err(error);
    }
    // What the node made must weigh what it was made from.
    if let Some(want) = total
        && let Some(got) = link.disk_use(&part).await
        && got != want
    {
        let _ = link.delete(&part, true).await;
        return Err(FilesError(format!("Transfer incomplete: {} has {got} of {want} bytes.", plan.to)));
    }
    if plan.replace.is_none() {
        control.check()?;
        if link.seen(plan.to).await.is_ok() {
            let _ = link.delete(&part, true).await;
            return Err(FilesError(format!("'{}' already exists (it appeared while the copy ran).", leaf(plan.to, false))));
        }
    }
    link.put_in_place(&part, plan.to).await?;
    if let Some(total) = total {
        report(total, total);
    }
    Ok(())
}

/// Carries the item of `plan`. `report` is told the bytes that went and
/// the bytes there are.
pub(crate) async fn carry(plan: Plan<'_>, control: &Control, report: &mut (dyn FnMut(u64, u64) + Send)) -> Result<Carried, FilesError> {
    let Plan { src, dst, from, to, .. } = plan;
    let seen = guard(control, IDLE, src.seen(from)).await?;
    let in_place_move = plan.same && plan.is_move;
    if seen.link && seen.dir && !in_place_move {
        return Ok(Carried { link_itself: true, ..Carried::default() });
    }
    let is_dir = seen.dir && !seen.link;
    // A file over a file gives way only when the new one is whole (it is put
    // in its place at the end). A folder, and whatever a folder is to take the
    // place of, goes first.
    let file_over_file = plan.replace == Some(false) && !is_dir;
    if let Some(existing_is_dir) = plan.replace
        && !file_over_file
    {
        control.check()?;
        guard(control, REMOVAL, dst.remove(to, existing_is_dir)).await?;
    }
    if in_place_move {
        // A rename onto a name that was free must not write over what came
        // since.
        if plan.replace.is_none() {
            ensure_free(dst, to, control).await?;
        }
        let rename = async { if file_over_file { dst.put_in_place(from, to).await } else { dst.rename(from, to).await } };
        match guard(control, REMOVAL, rename).await {
            Ok(()) => {
                report(1, 1);
                return Ok(Carried::default());
            }
            // Another drive: copied, and then removed.
            Err(_) if dst.is_local() && !control.is_cancelled() => {}
            Err(error) => return Err(error),
        }
    }
    if plan.same
        && !plan.is_move
        && let End::Node(link) = dst
        && link.copies_in_place()
    {
        copy_in_place(link, &plan, control, report).await?;
        return Ok(Carried::default());
    }

    let mut carried = Carried::default();
    if is_dir {
        let tree = src.walk(from, dst.is_local(), control).await?;
        guard(control, IDLE, dst.ensure_dir(to)).await?;
        for dir in &tree.dirs {
            control.check()?;
            guard(control, IDLE, dst.ensure_dir(&dst.nested(to, dir))).await?;
        }
        let mut before = 0u64;
        report(0, tree.total);
        for file in &tree.files {
            control.checkpoint().await?;
            let mut within_file = 0u64;
            let mut moved = |bytes: u64| {
                within_file += bytes;
                report((before + within_file).min(tree.total), tree.total);
            };
            let (one_from, one_to) = (src.nested(from, &file.rel), dst.nested(to, &file.rel));
            copy_file(OneFile { src, from: &one_from, dst, to: &one_to, size: file.size, overwrite: false }, control, &mut moved).await?;
            before += file.size;
        }
        carried.links = tree.links;
        carried.unnamed = tree.unnamed;
    } else {
        let mut sent = 0u64;
        let mut moved = |bytes: u64| {
            sent += bytes;
            report(sent.min(seen.size), seen.size);
        };
        copy_file(OneFile { src, from, dst, to, size: seen.size, overwrite: file_over_file }, control, &mut moved).await?;
    }
    if plan.is_move {
        // Only what arrived whole is taken from where it was.
        if carried.links == 0 && carried.unnamed == 0 {
            control.check()?;
            guard(control, REMOVAL, src.remove(from, is_dir)).await?;
        } else {
            carried.kept = true;
        }
    }
    Ok(carried)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_cannot_name_everything_a_node_can() {
        for good in ["a.txt", ".bashrc", "COM0", "console.log", "a b", "COM10", "lpt"] {
            assert!(windows_name(good), "{good}");
        }
        for bad in ["a:b", "end.", "end ", "", "what?", "a\\b", "CON", "con.txt", "NUL", "com1", "LPT9.log", "a\tb", "x|y"] {
            assert!(!windows_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_leaf_is_the_last_name_of_a_path() {
        assert_eq!(leaf("/var/log/", false), "log");
        assert_eq!(leaf("/a/b\\c", false), "b\\c");
        assert_eq!(leaf(r"C:\Dev\x.txt", true), "x.txt");
    }

    #[test]
    fn a_child_of_the_root_has_one_slash() {
        let node = End::Local;
        assert!(node.is_local());
        assert_eq!(remote_child("/", "a"), "/a");
    }
}
