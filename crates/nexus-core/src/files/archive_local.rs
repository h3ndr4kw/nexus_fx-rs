//! Compress and extract on this computer. `tar.gz`, `tar` and `zip` are done
//! with the `tar`, `flate2` and `zip` crates, entry by entry, so that the
//! progress and the failures are exact and no program is needed;
//! `tar.bz2` and `tar.xz` are extracted with `tar.exe` (bsdtar, in System32
//! since Windows 10 1803).
//!
//! Nothing half made is left at a name: an archive is written to a part
//! file and renamed when whole, and a folder that Extract made is removed
//! when the run fails (it is only ever removed if this run made it).

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use crate::files::archive::{ArchiveFormat, ArchiveKind, Progress, ProgressTracker, is_tool_message};
use crate::files::local::FilesError;
use crate::files::transfer::engine::part_name;

type Report<'a> = &'a mut dyn FnMut(Progress);

fn fail(path: &Path, what: &str, e: impl std::fmt::Display) -> FilesError {
    FilesError(format!("{what} {}: {e}", path.display()))
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Removes what a run made unless the run says it is whole: also when the
/// run panics (a crate meeting a hostile archive), where nothing else would.
struct Cleanup {
    path: PathBuf,
    folder: bool,
    armed: bool,
}

impl Cleanup {
    fn file(path: &Path) -> Cleanup {
        Cleanup { path: path.to_path_buf(), folder: false, armed: true }
    }

    fn folder(path: &Path) -> Cleanup {
        Cleanup { path: path.to_path_buf(), folder: true, armed: true }
    }

    fn done(&mut self) {
        self.armed = false;
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if self.armed {
            let _ = if self.folder { fs::remove_dir_all(&self.path) } else { fs::remove_file(&self.path) };
        }
    }
}

/// A thing to put in an archive: its name inside (with `/`), where it is.
struct Item {
    rel: String,
    path: PathBuf,
    kind: Kind,
}

enum Kind {
    Dir,
    File(u64),
    Link(PathBuf),
}

fn walk(path: &Path, rel: &str, out: &mut Vec<Item>) -> Result<(), FilesError> {
    let meta = fs::symlink_metadata(path).map_err(|e| fail(path, "Cannot read", e))?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(path).map_err(|e| fail(path, "Cannot read the link", e))?;
        out.push(Item { rel: rel.to_string(), path: path.to_path_buf(), kind: Kind::Link(target) });
    } else if meta.is_dir() {
        out.push(Item { rel: rel.to_string(), path: path.to_path_buf(), kind: Kind::Dir });
        let mut children: Vec<_> = fs::read_dir(path)
            .map_err(|e| fail(path, "Cannot read the folder", e))?
            .map(|c| c.map(|c| c.file_name()).map_err(|e| fail(path, "Cannot read the folder", e)))
            .collect::<Result<_, _>>()?;
        children.sort();
        for name in children {
            let name_text = name.to_string_lossy();
            walk(&path.join(&name), &format!("{rel}/{name_text}"), out)?;
        }
    } else if meta.is_file() {
        out.push(Item { rel: rel.to_string(), path: path.to_path_buf(), kind: Kind::File(meta.len()) });
    } else {
        return Err(FilesError(format!("{} is not a file, a folder or a link.", path.display())));
    }
    Ok(())
}

/// Archives `names` (in `dir`) as `archive_name` in `dir`. `archive_name`
/// is one name (the caller has checked it); a name that is taken is
/// refused, also when it appears while the archive is written.
pub fn compress_local(dir: &str, names: &[String], archive_name: &str, format: ArchiveFormat, report: Report) -> Result<(), FilesError> {
    let dir = Path::new(dir);
    let archive = dir.join(archive_name);
    if exists(&archive) {
        return Err(FilesError(format!("'{archive_name}' already exists.")));
    }
    let mut items = Vec::new();
    for name in names {
        let path = dir.join(name);
        if !exists(&path) {
            return Err(FilesError(format!("'{name}' is gone.")));
        }
        walk(&path, name, &mut items)?;
    }
    let sizes = items.iter().map(|i| (i.rel.clone(), if let Kind::File(n) = i.kind { n } else { 0 })).collect();
    let mut tracker = ProgressTracker::new(&mut *report).sizes(sizes);
    tracker.start();

    let part = dir.join(part_name(archive_name));
    let mut guard = Cleanup::file(&part);
    let written = match format {
        ArchiveFormat::TarGz => write_tar_gz(&part, &items, &mut tracker),
        ArchiveFormat::Zip => write_zip(&part, &items, &mut tracker),
    };
    written?;
    if exists(&archive) {
        return Err(FilesError(format!("'{archive_name}' already exists (it appeared while the archive was made).")));
    }
    fs::rename(&part, &archive).map_err(|e| fail(&archive, "Cannot write", e))?;
    guard.done();
    tracker.finish();
    Ok(())
}

fn create_part(part: &Path) -> Result<File, FilesError> {
    fs::OpenOptions::new().write(true).create_new(true).open(part).map_err(|e| fail(part, "Cannot write", e))
}

fn write_tar_gz(part: &Path, items: &[Item], tracker: &mut ProgressTracker<impl FnMut(Progress)>) -> Result<(), FilesError> {
    let encoder = GzEncoder::new(create_part(part)?, Compression::default());
    let mut builder = tar::Builder::new(encoder);
    builder.follow_symlinks(false);
    for item in items {
        let put = match &item.kind {
            Kind::Dir => builder.append_dir(&item.rel, &item.path),
            Kind::File(_) | Kind::Link(_) => builder.append_path_with_name(&item.path, &item.rel),
        };
        put.map_err(|e| fail(&item.path, "Cannot archive", e))?;
        tracker.add_entry(&item.rel, if let Kind::File(n) = item.kind { n } else { 0 });
    }
    let mut encoder = builder.into_inner().map_err(|e| fail(part, "Cannot write", e))?.finish().map_err(|e| fail(part, "Cannot write", e))?;
    encoder.flush().map_err(|e| fail(part, "Cannot write", e))
}

fn write_zip(part: &Path, items: &[Item], tracker: &mut ProgressTracker<impl FnMut(Progress)>) -> Result<(), FilesError> {
    use zip::write::SimpleFileOptions;
    let mut zip = zip::ZipWriter::new(create_part(part)?);
    let bad = |e: &dyn std::fmt::Display| FilesError(format!("Cannot write {}: {e}", part.display()));
    for item in items {
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        match &item.kind {
            Kind::Dir => zip.add_directory(format!("{}/", item.rel), options.unix_permissions(0o755)).map_err(|e| bad(&e))?,
            Kind::Link(target) => {
                zip.add_symlink(item.rel.clone(), target.to_string_lossy().replace('\\', "/"), options).map_err(|e| bad(&e))?
            }
            Kind::File(size) => {
                zip.start_file(item.rel.clone(), options.unix_permissions(0o644).large_file(*size >= u32::MAX as u64)).map_err(|e| bad(&e))?;
                let mut file = File::open(&item.path).map_err(|e| fail(&item.path, "Cannot read", e))?;
                io::copy(&mut file, &mut zip).map_err(|e| fail(&item.path, "Cannot archive", e))?;
            }
        }
        tracker.add_entry(&item.rel, if let Kind::File(n) = item.kind { n } else { 0 });
    }
    zip.finish().map_err(|e| bad(&e))?.flush().map_err(|e| bad(&e))
}

// ---- Extract ----

/// Why a name inside an archive cannot be written here, or `None`.
/// A name must be relative, stay below the folder, and be a name that this
/// computer writes as it is (no `\`, no drive letter or stream `:`, no
/// device names, no trailing dot or space that Windows would drop).
pub fn unsafe_entry(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("it has no name");
    }
    if name.contains('\\') || name.contains(|c: char| c < ' ') {
        return Some("its name has a \\ or a control character");
    }
    if name.starts_with('/') {
        return Some("its name is absolute");
    }
    for part in name.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Some("its name goes up out of the folder"),
            _ => {}
        }
        if part.contains([':', '*', '?', '"', '<', '>', '|']) {
            return Some("its name has a character that Windows cannot keep (: * ? \" < > |)");
        }
        if part.ends_with(['.', ' ']) {
            return Some("its name ends with a dot or a space");
        }
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit() && stem != "COM0" && stem != "LPT0");
        if reserved {
            return Some("its name is that of a device");
        }
    }
    None
}

/// Whether a link at `entry` that leads to `target` stays below the folder.
fn link_stays_inside(entry: &str, target: &str) -> bool {
    if target.starts_with('/') || target.starts_with('\\') || target.contains(':') {
        return false;
    }
    // The depth of the folder that holds the link.
    let mut depth = entry.split('/').filter(|p| !p.is_empty() && *p != ".").count() as i64 - 1;
    for part in target.replace('\\', "/").split('/') {
        match part {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => depth += 1,
        }
    }
    true
}

/// A name as the set of links keeps it: no `./`, no trailing `/`.
fn plain(name: &str) -> String {
    name.split('/').filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>().join("/")
}

/// Whether the way a link at `entry` leads to `target` goes through a link
/// made earlier and then up with `..`: where that ends is up to the link.
fn goes_through_link(links: &std::collections::HashSet<String>, entry: &str, target: &str) -> bool {
    let mut stack: Vec<&str> = entry.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    stack.pop();
    let mut through = (1..=stack.len()).any(|n| links.contains(&stack[..n].join("/")));
    for part in target.replace('\\', "/").split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if through {
                    return true;
                }
                stack.pop();
            }
            _ => {
                stack.push(part);
                through |= links.contains(&stack.join("/"));
            }
        }
    }
    false
}

fn refused(name: &str, why: &str) -> FilesError {
    FilesError(format!("Refused '{name}': {why}."))
}

/// Unpacks `archive_path` into the new folder `dest_dir` (it must not
/// exist, its parent must).
pub fn extract_local(archive_path: &str, dest_dir: &str, kind: ArchiveKind, report: Report) -> Result<(), FilesError> {
    let (archive, dest) = (Path::new(archive_path), Path::new(dest_dir));
    if exists(dest) {
        return Err(FilesError(format!("'{dest_dir}' already exists.")));
    }
    if !archive.is_file() {
        return Err(FilesError(format!("'{archive_path}' does not exist.")));
    }
    fs::create_dir(dest).map_err(|e| fail(dest, "Cannot create", e))?;
    // From here the folder is this run's: it goes unless the run is whole.
    let mut guard = Cleanup::folder(dest);
    let mut tracker = ProgressTracker::new(&mut *report).bsdtar(matches!(kind, ArchiveKind::TarBz2 | ArchiveKind::TarXz));
    tracker.start();
    let result = match kind {
        ArchiveKind::TarGz | ArchiveKind::Tar => extract_tar(archive, dest, kind == ArchiveKind::TarGz, &mut tracker),
        ArchiveKind::Zip => extract_zip(archive, dest, &mut tracker),
        ArchiveKind::TarBz2 | ArchiveKind::TarXz => extract_with_bsdtar(archive, dest, &mut tracker),
    };
    result?;
    guard.done();
    tracker.finish();
    Ok(())
}

fn extract_tar(archive: &Path, dest: &Path, gz: bool, tracker: &mut ProgressTracker<impl FnMut(Progress)>) -> Result<(), FilesError> {
    let file = File::open(archive).map_err(|e| fail(archive, "Cannot read", e))?;
    let reader: Box<dyn Read> = if gz { Box::new(GzDecoder::new(BufReader::new(file))) } else { Box::new(BufReader::new(file)) };
    let mut tar = tar::Archive::new(reader);
    tar.set_preserve_permissions(false);
    tar.set_unpack_xattrs(false);
    let bad = |e: io::Error| fail(archive, "Cannot read", e);
    // The names of the symbolic links made so far: a later link may not
    // lead through one of them (`a/b` -> `..`, then `x` -> `a/b/..`).
    let mut links = std::collections::HashSet::<String>::new();
    for entry in tar.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        let name = entry.path().map_err(bad)?.to_string_lossy().into_owned();
        if let Some(why) = unsafe_entry(&name) {
            return Err(refused(&name, why));
        }
        let link = entry.header().entry_type();
        if link.is_symlink() || link.is_hard_link() {
            let target = entry.link_name().map_err(bad)?.map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
            // A hard link names a file of the archive; a symbolic link is
            // read from the folder it is in.
            let inside = if link.is_hard_link() {
                unsafe_entry(&target).is_none() && !links.contains(&plain(&target))
            } else {
                link_stays_inside(&name, &target)
            };
            if !inside || goes_through_link(&links, &name, &target) {
                return Err(refused(&name, "it is a link that leads out of the folder"));
            }
            if link.is_symlink() {
                links.insert(plain(&name));
            }
        }
        if !entry.unpack_in(dest).map_err(|e| fail(&dest.join(&name), "Cannot write", e))? {
            return Err(refused(&name, "it would be written outside the folder"));
        }
        tracker.add_entry(name.trim_end_matches('/'), 0);
    }
    Ok(())
}

fn extract_zip(archive: &Path, dest: &Path, tracker: &mut ProgressTracker<impl FnMut(Progress)>) -> Result<(), FilesError> {
    let file = File::open(archive).map_err(|e| fail(archive, "Cannot read", e))?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| fail(archive, "Cannot read", e))?;
    // The total is known here, which Dart's is not.
    let mut sizes = std::collections::HashMap::new();
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|e| fail(archive, "Cannot read", e))?;
        sizes.insert(entry.name().trim_end_matches('/').to_string(), entry.size());
    }
    tracker.set_totals(Some(zip.len() as u64), Some(sizes.values().sum()));
    tracker.start();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| fail(archive, "Cannot read", e))?;
        let name = entry.name().to_string();
        if let Some(why) = unsafe_entry(&name) {
            return Err(refused(&name, why));
        }
        if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(refused(&name, "it is a link, which this computer does not make from a zip"));
        }
        let path = dest.join(name.trim_end_matches('/'));
        if entry.is_dir() {
            fs::create_dir_all(&path).map_err(|e| fail(&path, "Cannot create", e))?;
        } else {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|e| fail(parent, "Cannot create", e))?;
            }
            let mut out = File::create(&path).map_err(|e| fail(&path, "Cannot write", e))?;
            io::copy(&mut entry, &mut out).map_err(|e| fail(&path, "Cannot write", e))?;
        }
        tracker.add_entry(name.trim_end_matches('/'), entry.size());
    }
    Ok(())
}

/// `System32\tar.exe`.
pub fn bsdtar_path() -> Option<PathBuf> {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let path = root.join("System32").join("tar.exe");
    path.is_file().then_some(path)
}

fn extract_with_bsdtar(archive: &Path, dest: &Path, tracker: &mut ProgressTracker<impl FnMut(Progress)>) -> Result<(), FilesError> {
    let Some(exe) = bsdtar_path() else {
        return Err(FilesError::new("tar.exe was not found. It ships with Windows 10 version 1803 and later."));
    };
    let mut command = Command::new(exe);
    command.arg("-xvf").arg(archive).arg("-C").arg(dest).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let mut child = command.spawn().map_err(|e| FilesError(format!("'tar.exe' is not available on this computer: {e}")))?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    // bsdtar reports the entries on stderr; both are read, in turn, by
    // two threads that hand the lines over.
    let (sender, lines) = std::sync::mpsc::channel::<String>();
    let readers: Vec<_> = [stdout.map(|s| Box::new(s) as Box<dyn Read + Send>), stderr.map(|s| Box::new(s) as Box<dyn Read + Send>)]
        .into_iter()
        .flatten()
        .map(|stream| {
            let sender = sender.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                    if sender.send(String::from_utf8_lossy(&line).trim_end_matches('\r').to_string()).is_err() {
                        break;
                    }
                }
            })
        })
        .collect();
    drop(sender);
    let mut tail: Vec<String> = Vec::new();
    for line in lines {
        tail.push(line.clone());
        if tail.len() > 40 {
            tail.remove(0);
        }
        tracker.add_line(&line);
    }
    for reader in readers {
        let _ = reader.join();
    }
    let status = child.wait().map_err(|e| FilesError(format!("'tar.exe' did not report how it ended: {e}")))?;
    if status.success() {
        return Ok(());
    }
    let messages: Vec<&String> = tail.iter().filter(|l| is_tool_message(l)).collect();
    let said = if messages.is_empty() { tail.iter().collect::<Vec<_>>() } else { messages };
    let said = said.iter().map(|l| l.as_str()).collect::<Vec<_>>().join("\n");
    Err(FilesError(if said.trim().is_empty() { format!("tar.exe exited with code {}", status.code().unwrap_or(-1)) } else { said.trim().to_string() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp() -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("nexus-archive-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    /// `src`: a file with spaces, a folder with a file and an empty folder.
    fn sources(dir: &Path) {
        fs::write(dir.join("my file é.txt"), b"hello").unwrap();
        fs::create_dir_all(dir.join("d").join("empty")).unwrap();
        fs::write(dir.join("d").join("inner.bin"), vec![7u8; 5000]).unwrap();
    }

    fn compress(dir: &Path, names: &[&str], archive: &str, format: ArchiveFormat) -> (Result<(), FilesError>, Vec<Progress>) {
        let mut seen = Vec::new();
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let result = compress_local(&s(dir), &names, archive, format, &mut |p| seen.push(p));
        (result, seen)
    }

    fn extract(archive: &Path, dest: &Path, kind: ArchiveKind) -> (Result<(), FilesError>, Vec<Progress>) {
        let mut seen = Vec::new();
        let result = extract_local(&s(archive), &s(dest), kind, &mut |p| seen.push(p));
        (result, seen)
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".nexus-part")).collect()
    }

    fn check_tree(root: &Path) {
        assert_eq!(fs::read(root.join("my file é.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(root.join("d").join("inner.bin")).unwrap(), vec![7u8; 5000]);
        assert!(root.join("d").join("empty").is_dir());
    }

    #[test]
    fn tar_gz_round_trip_with_progress() {
        let dir = temp();
        sources(&dir);
        let (result, seen) = compress(&dir, &["my file é.txt", "d"], "out.tar.gz", ArchiveFormat::TarGz);
        result.unwrap();
        assert!(dir.join("out.tar.gz").is_file() && leftovers(&dir).is_empty());
        let end = seen.last().unwrap();
        assert_eq!((end.entries_done, end.entries_total, end.bytes_done, end.bytes_total), (4, Some(4), 5005, Some(5005)));
        assert_eq!(seen[0].bytes_total, Some(5005));
        assert!(seen.iter().all(|p| p.fraction().is_none_or(|f| f <= 1.0)));
        let into = dir.join("into");
        let (result, seen) = extract(&dir.join("out.tar.gz"), &into, ArchiveKind::TarGz);
        result.unwrap();
        check_tree(&into);
        assert_eq!(seen.last().unwrap().entries_done, 4);
    }

    #[test]
    fn zip_round_trip_knows_its_total_when_it_extracts() {
        let dir = temp();
        sources(&dir);
        compress(&dir, &["my file é.txt", "d"], "out.zip", ArchiveFormat::Zip).0.unwrap();
        assert!(leftovers(&dir).is_empty());
        let into = dir.join("into");
        let (result, seen) = extract(&dir.join("out.zip"), &into, ArchiveKind::Zip);
        result.unwrap();
        check_tree(&into);
        let end = seen.last().unwrap();
        assert_eq!((end.entries_done, end.entries_total, end.bytes_total), (4, Some(4), Some(5005)));
    }

    #[test]
    fn a_plain_tar_is_extracted_too() {
        let dir = temp();
        sources(&dir);
        let mut builder = tar::Builder::new(File::create(dir.join("p.tar")).unwrap());
        builder.append_dir_all("d", dir.join("d")).unwrap();
        builder.append_path_with_name(dir.join("my file é.txt"), "my file é.txt").unwrap();
        builder.finish().unwrap();
        drop(builder);
        let into = dir.join("into");
        extract(&dir.join("p.tar"), &into, ArchiveKind::Tar).0.unwrap();
        check_tree(&into);
    }

    #[test]
    fn a_taken_name_is_refused_and_nothing_is_touched() {
        let dir = temp();
        sources(&dir);
        fs::write(dir.join("out.zip"), b"mine").unwrap();
        let (result, _) = compress(&dir, &["d"], "out.zip", ArchiveFormat::Zip);
        assert_eq!(result.unwrap_err().0, "'out.zip' already exists.");
        assert_eq!(fs::read(dir.join("out.zip")).unwrap(), b"mine");
        assert!(leftovers(&dir).is_empty());
    }

    #[test]
    fn a_source_that_is_gone_leaves_no_part_and_no_archive() {
        let dir = temp();
        sources(&dir);
        let (result, _) = compress(&dir, &["d", "missing"], "out.tar.gz", ArchiveFormat::TarGz);
        assert_eq!(result.unwrap_err().0, "'missing' is gone.");
        assert!(!dir.join("out.tar.gz").exists() && leftovers(&dir).is_empty());
    }

    #[test]
    fn a_source_that_cannot_be_read_leaves_no_part_and_no_archive() {
        let dir = temp();
        sources(&dir);
        // A file held open without sharing cannot be read on Windows; elsewhere
        // this case is not reachable, so the test only runs here.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _held = fs::OpenOptions::new().read(true).write(true).share_mode(0).open(dir.join("d").join("inner.bin")).unwrap();
            let (result, _) = compress(&dir, &["d"], "out.tar.gz", ArchiveFormat::TarGz);
            let error = result.unwrap_err().0;
            assert!(error.contains("inner.bin"), "{error}");
            assert!(!dir.join("out.tar.gz").exists() && leftovers(&dir).is_empty());
        }
    }

    #[test]
    fn a_corrupt_archive_leaves_no_folder() {
        let dir = temp();
        fs::write(dir.join("bad.tar.gz"), b"this is not gzip at all").unwrap();
        fs::write(dir.join("bad.zip"), b"PK this is not a zip").unwrap();
        for (name, kind) in [("bad.tar.gz", ArchiveKind::TarGz), ("bad.zip", ArchiveKind::Zip), ("bad.tar.gz", ArchiveKind::Tar)] {
            let into = dir.join("into");
            let (result, _) = extract(&dir.join(name), &into, kind);
            assert!(result.is_err(), "{name}");
            assert!(!into.exists(), "{name}");
        }
    }

    #[test]
    fn extract_onto_an_existing_folder_refuses_and_leaves_it_alone() {
        let dir = temp();
        sources(&dir);
        compress(&dir, &["d"], "out.zip", ArchiveFormat::Zip).0.unwrap();
        fs::create_dir(dir.join("into")).unwrap();
        fs::write(dir.join("into").join("keep.txt"), b"keep").unwrap();
        let (result, _) = extract(&dir.join("out.zip"), &dir.join("into"), ArchiveKind::Zip);
        assert!(result.unwrap_err().0.ends_with("already exists."));
        assert_eq!(fs::read(dir.join("into").join("keep.txt")).unwrap(), b"keep");
        let (result, _) = extract(&dir.join("nothing.zip"), &dir.join("other"), ArchiveKind::Zip);
        assert!(result.unwrap_err().0.ends_with("does not exist."));
        assert!(!dir.join("other").exists());
    }

    /// A tar with the raw name `name` (the builder refuses `..` itself).
    fn tar_with(path: &Path, name: &str, kind: tar::EntryType, link: Option<&str>) {
        tar_all(path, &[(name, kind, link)]);
    }

    fn tar_all(path: &Path, entries: &[(&str, tar::EntryType, Option<&str>)]) {
        let mut out = File::create(path).unwrap();
        for (name, kind, link) in entries {
            let mut header = tar::Header::new_gnu();
            let mut bytes = [0u8; 100];
            bytes[..name.len()].copy_from_slice(name.as_bytes());
            header.as_old_mut().name = bytes;
            header.set_entry_type(*kind);
            header.set_mode(0o644);
            if let Some(link) = link {
                header.set_link_name(link).unwrap();
            }
            let body: &[u8] = if *kind == tar::EntryType::Regular { b"x" } else { b"" };
            header.set_size(body.len() as u64);
            header.set_cksum();
            out.write_all(header.as_bytes()).unwrap();
            out.write_all(body).unwrap();
            if !body.is_empty() {
                out.write_all(&[0u8; 511]).unwrap();
            }
        }
        out.write_all(&[0u8; 1024]).unwrap();
    }

    #[test]
    fn a_link_that_leads_up_through_a_link_made_before_is_seen() {
        use std::collections::HashSet;
        let none = HashSet::new();
        assert!(!goes_through_link(&none, "a/l", "../x"));
        let links: HashSet<String> = ["a/b".to_string()].into();
        // `a/b` may lead anywhere inside; going up from it is where it ends that matters.
        assert!(goes_through_link(&links, "x", "a/b/.."));
        assert!(goes_through_link(&links, "./x", "./a/b/../.."));
        assert!(!goes_through_link(&links, "x", "a/b"));
        assert!(!goes_through_link(&links, "x", "a/c/.."));
        // The folder the link is in is itself a link.
        assert!(goes_through_link(&links, "a/b/l", ".."));
        assert!(!goes_through_link(&links, "a/c/l", ".."));
    }

    #[test]
    fn a_chain_of_links_that_ends_outside_is_refused_and_leaves_no_folder() {
        let dir = temp();
        let archive = dir.join("chain.tar");
        tar_all(&archive, &[("a", tar::EntryType::Directory, None), ("a/b", tar::EntryType::Symlink, Some("..")), ("x", tar::EntryType::Symlink, Some("a/b/.."))]);
        let into = dir.join("into");
        let (result, _) = extract(&archive, &into, ArchiveKind::Tar);
        // Where links cannot be made (no privilege on Windows) the first one fails; where they can, the second is refused.
        let error = result.unwrap_err().0;
        assert!(!into.exists(), "{error}");
        if error.starts_with("Refused") {
            assert!(error.contains("'x'") && error.contains("link"), "{error}");
        }
        // A hard link to a link made before is refused before anything is made of it.
        let archive = dir.join("hard.tar");
        tar_all(&archive, &[("l", tar::EntryType::Symlink, Some("f")), ("h", tar::EntryType::Link, Some("l"))]);
        let (result, _) = extract(&archive, &dir.join("into2"), ArchiveKind::Tar);
        assert!(result.is_err());
        assert!(!dir.join("into2").exists());
    }

    #[test]
    fn a_tar_that_would_write_outside_is_refused_and_leaves_no_folder() {
        let dir = temp();
        let cases: [(&str, tar::EntryType, Option<&str>); 8] = [
            ("../evil.txt", tar::EntryType::Regular, None),
            ("a/../../evil.txt", tar::EntryType::Regular, None),
            ("/abs/evil.txt", tar::EntryType::Regular, None),
            ("C:/evil.txt", tar::EntryType::Regular, None),
            ("a\\b.txt", tar::EntryType::Regular, None),
            ("link", tar::EntryType::Symlink, Some("../../outside")),
            ("link", tar::EntryType::Symlink, Some("/etc")),
            ("hard", tar::EntryType::Link, Some("../x")),
        ];
        for (n, (name, kind, link)) in cases.iter().enumerate() {
            let archive = dir.join(format!("evil{n}.tar"));
            tar_with(&archive, name, *kind, *link);
            let into = dir.join(format!("into{n}"));
            let (result, _) = extract(&archive, &into, ArchiveKind::Tar);
            let error = result.unwrap_err().0;
            assert!(error.starts_with("Refused '"), "{name}: {error}");
            assert!(!into.exists(), "{name}");
        }
        assert!(!dir.join("evil.txt").exists());
    }

    #[test]
    fn a_zip_that_would_write_outside_is_refused_and_leaves_no_folder() {
        let dir = temp();
        for (n, name) in ["../evil.txt", "a/../../evil.txt", "/abs.txt", "C:/evil.txt", "a\\b.txt", "nul.txt", "x/aux", "trail."].iter().enumerate() {
            let archive = dir.join(format!("evil{n}.zip"));
            let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
            zip.start_file(name.to_string(), zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
            zip.finish().unwrap();
            let into = dir.join(format!("into{n}"));
            let (result, _) = extract(&archive, &into, ArchiveKind::Zip);
            let error = result.unwrap_err().0;
            assert!(error.starts_with("Refused '"), "{name}: {error}");
            assert!(!into.exists(), "{name}");
        }
        assert!(!dir.join("evil.txt").exists());
    }

    #[test]
    fn what_is_safe_to_write_and_what_is_not() {
        assert_eq!(unsafe_entry("a/b/c.txt"), None);
        assert_eq!(unsafe_entry("./a/"), None);
        assert_eq!(unsafe_entry("a b/é.txt"), None);
        assert_eq!(unsafe_entry("COM10.txt"), None);
        assert!(unsafe_entry("").is_some());
        assert!(unsafe_entry("a/../b").is_some());
        assert!(unsafe_entry("Nul").is_some());
        assert!(unsafe_entry("conin$").is_some());
        assert!(unsafe_entry("LPT1.log").is_some());
        assert!(unsafe_entry("a:b").is_some());
        assert!(unsafe_entry("a ").is_some());
        assert!(link_stays_inside("a/l", "b/c"));
        assert!(link_stays_inside("a/b/l", "../x"));
        assert!(!link_stays_inside("a/l", "../../x"));
        assert!(!link_stays_inside("l", ".."));
        assert!(!link_stays_inside("a/l", "/etc"));
        assert!(!link_stays_inside("a/l", "C:\\x"));
    }

    #[test]
    fn tar_bz2_and_tar_xz_come_out_through_tar_exe() {
        let Some(exe) = bsdtar_path() else {
            eprintln!("skipped: no System32\\tar.exe on this machine");
            return;
        };
        let dir = temp();
        sources(&dir);
        for (flag, name, kind) in [("-cjf", "o.tar.bz2", ArchiveKind::TarBz2), ("-cJf", "o.tar.xz", ArchiveKind::TarXz)] {
            let made = Command::new(&exe).arg(flag).arg(dir.join(name)).arg("-C").arg(&dir).arg("my file é.txt").arg("d").status().unwrap();
            assert!(made.success());
            let into = dir.join(format!("into-{name}"));
            let (result, seen) = extract(&dir.join(name), &into, kind);
            result.unwrap();
            check_tree(&into);
            assert!(seen.last().unwrap().entries_done >= 3);
            // A broken one fails with what tar.exe said and leaves no folder.
            fs::write(dir.join(format!("bad-{name}")), b"not an archive").unwrap();
            let bad = dir.join(format!("bad-into-{name}"));
            let (result, _) = extract(&dir.join(format!("bad-{name}")), &bad, kind);
            assert!(!result.unwrap_err().0.is_empty());
            assert!(!bad.exists());
        }
    }
}
