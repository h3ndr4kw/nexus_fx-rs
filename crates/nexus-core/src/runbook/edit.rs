//! Editing a notebook: what is done to its blocks, how it is saved, what is
//! found in it, and the images beside it (`interactive_runbook_sidebar_document.dart`,
//! `notebook_images.dart`, `toggleNotebookTask`).

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Local};
use regex::Regex;

use crate::files::local::FilesError;
use crate::files::ops::already_exists;

use super::models::{PlaybookBlock, PlaybookBlockType, PlaybookDocument};
use super::parser::PlaybookParser;
use super::tree::{self, SUPPORTED_EXTENSIONS};

/// An id no parsed block has (those are `block_N`).
pub fn new_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("new_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// An empty block of `kind` (`_addBlockToDocument`).
pub fn new_block(kind: PlaybookBlockType) -> PlaybookBlock {
    match kind {
        PlaybookBlockType::Heading => PlaybookBlock::new_heading(new_id(), 2, ""),
        PlaybookBlockType::Text => PlaybookBlock::new_text(new_id(), ""),
        PlaybookBlockType::ScriptCell => PlaybookBlock::new_script_cell(new_id(), ""),
    }
}

pub fn index_of(doc: &PlaybookDocument, id: &str) -> Option<usize> {
    doc.blocks.iter().position(|b| b.id == id)
}

/// Puts an empty block at `at` (at the end when `at` is past it). Its id.
pub fn insert(doc: &mut PlaybookDocument, at: usize, kind: PlaybookBlockType) -> String {
    let block = new_block(kind);
    let id = block.id.clone();
    let at = at.min(doc.blocks.len());
    doc.blocks.insert(at, block);
    doc.is_modified = true;
    id
}

/// A block taken out, to be put back by undo.
#[derive(Clone, Debug)]
pub struct Deleted {
    pub block: PlaybookBlock,
    pub index: usize,
}

/// Takes the block out. The id of the block that is at its place after it.
pub fn delete(doc: &mut PlaybookDocument, id: &str) -> Option<(Deleted, Option<String>)> {
    let index = index_of(doc, id)?;
    let block = doc.blocks.remove(index);
    doc.is_modified = true;
    let next = doc.blocks.get(index.min(doc.blocks.len().saturating_sub(1))).map(|b| b.id.clone());
    Some((Deleted { block, index }, next))
}

/// `_undoDeleteBlock`: back where it was.
pub fn restore(doc: &mut PlaybookDocument, mut deleted: Deleted) -> String {
    if index_of(doc, &deleted.block.id).is_some() {
        deleted.block.id = new_id();
    }
    let id = deleted.block.id.clone();
    let at = deleted.index.min(doc.blocks.len());
    doc.blocks.insert(at, deleted.block);
    doc.is_modified = true;
    id
}

/// A copy of `block` put at `at`. Its id.
pub fn insert_copy(doc: &mut PlaybookDocument, at: usize, block: &PlaybookBlock) -> String {
    let mut copy = block.clone();
    copy.id = new_id();
    let id = copy.id.clone();
    let at = at.min(doc.blocks.len());
    doc.blocks.insert(at, copy);
    doc.is_modified = true;
    id
}

/// Moves the block `delta` places; false at the ends.
pub fn move_by(doc: &mut PlaybookDocument, id: &str, delta: isize) -> bool {
    let Some(index) = index_of(doc, id) else { return false };
    let target = index as isize + delta;
    if target < 0 || target >= doc.blocks.len() as isize {
        return false;
    }
    let block = doc.blocks.remove(index);
    doc.blocks.insert(target as usize, block);
    doc.is_modified = true;
    true
}

/// Where `query` is in `text`, without regard to case, not overlapping: byte
/// ranges of `text`.
pub fn match_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let wanted: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    // The lower case of `text`, and for each of its characters the byte range it came from.
    let folded: Vec<(char, usize, usize)> =
        text.char_indices().flat_map(|(at, c)| c.to_lowercase().map(move |l| (l, at, at + c.len_utf8()))).collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i + wanted.len() <= folded.len() {
        if folded[i..i + wanted.len()].iter().map(|f| f.0).eq(wanted.iter().copied()) {
            found.push(folded[i].1..folded[i + wanted.len() - 1].2);
            i += wanted.len();
        } else {
            i += 1;
        }
    }
    found
}

/// Every match of `query` in the blocks: the block and which match of it.
pub fn find(doc: &PlaybookDocument, query: &str) -> Vec<(usize, usize)> {
    let query = query.trim();
    doc.blocks.iter().enumerate().flat_map(|(b, block)| (0..match_ranges(&block.content, query).len()).map(move |m| (b, m))).collect()
}

static TASK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^((?:\s*>)*\s*(?:[-*+]|\d{1,9}[.)])\s+)\[([ xX])\]").unwrap());

/// Ticks or unticks the box of the task on `line`.
pub fn toggle_task(source: &str, line: usize) -> String {
    let mut lines: Vec<String> = source.split('\n').map(str::to_string).collect();
    let Some(text) = lines.get(line) else { return source.to_string() };
    let Some(m) = TASK_RE.captures(text) else { return source.to_string() };
    let ticked = m[2].eq_ignore_ascii_case("x");
    let end = m.get(0).unwrap().end();
    let next = format!("{}[{}]{}", &m[1], if ticked { ' ' } else { 'x' }, &text[end..]);
    lines[line] = next;
    lines.join("\n")
}

fn io_error(action: &str, e: impl std::fmt::Display) -> FilesError {
    FilesError(format!("Could not {action}: {e}"))
}

/// The text a file of this kind holds.
fn bytes_of(doc: &PlaybookDocument, path: &Path) -> Result<Vec<u8>, FilesError> {
    let ext = tree::extension(&tree::file_name(path));
    Ok(match ext.as_str() {
        ".nxnb" | ".md" | ".markdown" => PlaybookParser::serialize_to_markdown(doc).into_bytes(),
        ".docx" => {
            let existing = fs::read(path).ok();
            PlaybookParser::serialize_to_docx(doc, existing.as_deref()).map_err(|e| io_error("write the Word file", e))?
        }
        _ => doc.blocks.iter().map(|b| b.content.as_str()).collect::<Vec<_>>().join("\n\n").into_bytes(),
    })
}

/// Writes through a file beside it, so a write that fails leaves the old one
/// whole (Dart writes over it).
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".nexus-part");
    let part = PathBuf::from(part);
    let written = fs::write(&part, bytes).and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

/// `_saveDocument`.
pub fn save(doc: &PlaybookDocument, path: &Path) -> Result<(), FilesError> {
    let name = tree::file_name(path);
    let bytes = bytes_of(doc, path)?;
    write_whole(path, &bytes).map_err(|e| io_error(&format!("save \"{name}\""), e))
}

/// `:w <name>`: a new `.nxnb` in `dir` with the text of the document. One that
/// is there is not written over (Dart does).
pub fn save_as(doc: &PlaybookDocument, dir: &Path, typed: &str) -> Result<PathBuf, FilesError> {
    let mut name = tree::validated(typed)?;
    let lower = name.to_ascii_lowercase();
    if let Some(ext) = [".nxnb"].iter().chain(SUPPORTED_EXTENSIONS.iter()).find(|e| lower.ends_with(**e)) {
        name.truncate(name.len() - ext.len());
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(FilesError("This field cannot be empty.".into()));
    }
    let file = format!("{name}.nxnb");
    let path = dir.join(&file);
    if path.exists() {
        return Err(already_exists(&file));
    }
    write_whole(&path, PlaybookParser::serialize_to_markdown(doc).as_bytes()).map_err(|e| io_error(&format!("save \"{file}\""), e))?;
    Ok(path)
}

// ---- images ----

pub const IMAGE_FOLDER: &str = "images";
pub const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "bmp", "webp"];

pub fn image_line(reference: &str) -> String {
    format!("![]({reference})")
}

/// A name for a new image beside `notebook`: `<notebook>-<stamp>[-n].<ext>`.
fn new_image_file(notebook: &Path, ext: &str, now: DateTime<Local>) -> Result<PathBuf, FilesError> {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    if !IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        return Err(FilesError(format!("'{ext}' is not a supported image type.")));
    }
    let dir = notebook.parent().ok_or_else(|| FilesError("Save the notebook before adding images.".into()))?.join(IMAGE_FOLDER);
    fs::create_dir_all(&dir).map_err(|e| io_error("make the images folder", e))?;
    let stem = notebook.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' }).collect();
    if stem.chars().all(|c| c == '.') {
        stem = "image".into();
    }
    let base = format!("{stem}-{}", now.format("%Y%m%d-%H%M%S"));
    let mut candidate = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{base}-{n}.{ext}"));
        n += 1;
    }
    Ok(candidate)
}

fn reference(file: &Path) -> String {
    format!("{IMAGE_FOLDER}/{}", tree::file_name(file))
}

/// An image from the clipboard; the reference to write in the text.
pub fn save_image(notebook: &Path, bytes: &[u8], ext: &str, now: DateTime<Local>) -> Result<String, FilesError> {
    let file = new_image_file(notebook, ext, now)?;
    fs::write(&file, bytes).map_err(|e| io_error("save the image", e))?;
    Ok(reference(&file))
}

/// A copy of an image file the person picked.
pub fn import_image(notebook: &Path, source: &Path, now: DateTime<Local>) -> Result<String, FilesError> {
    let ext = source.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let file = new_image_file(notebook, &ext, now)?;
    fs::copy(source, &file).map_err(|e| io_error("copy the image", e))?;
    Ok(reference(&file))
}

/// `_insertLineAtCursor`: `line` on a line of its own at byte `at`. The text
/// and where the cursor goes.
pub fn insert_line(text: &str, at: usize, line: &str) -> (String, usize) {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let (before, after) = text.split_at(at);
    let prefix = if !before.is_empty() && !before.ends_with('\n') { "\n" } else { "" };
    let suffix = if !after.is_empty() && !after.starts_with('\n') { "\n" } else { "" };
    let inserted = format!("{prefix}{line}{suffix}");
    (format!("{before}{inserted}{after}"), at + inserted.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use PlaybookBlockType::{Heading, ScriptCell, Text};

    fn doc() -> PlaybookDocument {
        PlaybookParser::parse_markdown("x.nxnb", "# Title\n\nText one\n\n```bash\nls\n```\n")
    }

    fn kinds(d: &PlaybookDocument) -> Vec<PlaybookBlockType> {
        d.blocks.iter().map(|b| b.block_type).collect()
    }

    #[test]
    fn blocks_are_inserted_deleted_restored_moved_and_copied() {
        let mut d = doc();
        let id = insert(&mut d, 1, ScriptCell);
        assert_eq!(kinds(&d), [Heading, ScriptCell, Text, ScriptCell]);
        assert!(d.is_modified);
        let (gone, next) = delete(&mut d, &id).unwrap();
        assert_eq!(gone.index, 1);
        assert_eq!(next, Some(d.blocks[1].id.clone()), "the block that took its place");
        assert_eq!(restore(&mut d, gone), id);
        assert_eq!(kinds(&d), [Heading, ScriptCell, Text, ScriptCell]);
        assert!(move_by(&mut d, &id, 1));
        assert_eq!(kinds(&d), [Heading, Text, ScriptCell, ScriptCell]);
        let first = d.blocks[0].id.clone();
        assert!(!move_by(&mut d, &first, -1));
        let original = d.blocks[1].clone();
        let copy = insert_copy(&mut d, 2, &original);
        assert_ne!(copy, original.id);
        assert_eq!(d.blocks[2].content, "Text one");
        let last = d.blocks.last().unwrap().id.clone();
        assert_eq!(delete(&mut d, &last).unwrap().1, Some(d.blocks.last().unwrap().id.clone()), "the last: the one before");
    }

    #[test]
    fn a_block_restored_into_a_document_read_again_gets_its_own_id() {
        let mut d = doc();
        let (gone, _) = delete(&mut d, "block_1").unwrap();
        let mut again = doc();
        let id = restore(&mut again, gone);
        assert_ne!(id, "block_1");
        assert_eq!(again.blocks.iter().filter(|b| b.id == "block_1").count(), 1);
    }

    #[test]
    fn a_word_file_with_a_control_character_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("e.docx");
        let mut d = doc();
        d.blocks[1].content = "a\u{1b}[31mred".into();
        save(&d, &path).unwrap();
        let back = PlaybookParser::load_from_path(&path).unwrap();
        assert!(back.blocks.iter().any(|b| b.content.contains("a[31mred")), "{back:?}");
    }

    #[test]
    fn the_search_is_without_case_and_gives_byte_ranges_of_the_text() {
        assert_eq!(match_ranges("Ls ls LS", "ls"), [0..2, 3..5, 6..8]);
        assert_eq!(match_ranges("é É", "é"), [0..2, 3..5]);
        assert_eq!(match_ranges("aaaa", "aa"), [0..2, 2..4]);
        assert!(match_ranges("abc", "").is_empty());
        assert_eq!(find(&doc(), "t"), [(0, 0), (0, 1), (1, 0), (1, 1)]);
    }

    #[test]
    fn a_task_box_is_ticked_and_unticked_and_other_lines_stay() {
        let text = "- [ ] a\n2) [X] b\nplain [ ]";
        assert_eq!(toggle_task(text, 0), "- [x] a\n2) [X] b\nplain [ ]");
        assert_eq!(toggle_task(text, 1), "- [ ] a\n2) [ ] b\nplain [ ]");
        assert_eq!(toggle_task(text, 2), text);
        assert_eq!(toggle_task(text, 9), text);
        assert_eq!(toggle_task("> [!NOTE]\n> - [ ] q", 1), "> [!NOTE]\n> - [x] q");
    }

    #[test]
    fn saving_keeps_the_fence_words_and_writes_each_kind_as_it_was_read() {
        let dir = tempfile::tempdir().unwrap();
        let md = dir.path().join("a.nxnb");
        let d = doc();
        save(&d, &md).unwrap();
        assert_eq!(fs::read_to_string(&md).unwrap(), "# Title\n\nText one\n\n```bash\nls\n```");
        let bare = PlaybookParser::parse_markdown("b.md", "```\nx\n```");
        assert_eq!(PlaybookParser::serialize_to_markdown(&bare), "```\nx\n```");
        let mut made = bare.clone();
        insert(&mut made, 1, ScriptCell);
        assert!(PlaybookParser::serialize_to_markdown(&made).ends_with("```sh\n\n```"), "a new cell is sh");
        let sh = dir.path().join("c.sh");
        fs::write(&sh, "echo 1\necho 2\n").unwrap();
        let script = PlaybookParser::load_from_path(&sh).unwrap();
        save(&script, &sh).unwrap();
        assert_eq!(fs::read_to_string(&sh).unwrap(), "echo 1\necho 2\n".trim_end());
        assert!(!dir.path().join("a.nxnb.nexus-part").exists());
    }

    #[test]
    fn a_word_file_is_saved_back_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.docx");
        save(&doc(), &path).unwrap();
        let back = PlaybookParser::load_from_path(&path).unwrap();
        assert!(back.blocks.iter().any(|b| b.content.contains("Text one")), "{back:?}");
    }

    #[test]
    fn save_as_makes_a_new_notebook_and_never_writes_over_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_as(&doc(), dir.path(), "copy.md").unwrap();
        assert_eq!(tree::file_name(&path), "copy.nxnb");
        assert!(save_as(&doc(), dir.path(), "copy").is_err());
        assert!(save_as(&doc(), dir.path(), "C:x").is_err());
        assert!(save_as(&doc(), dir.path(), ".nxnb").is_err());
    }

    #[test]
    fn images_go_beside_the_notebook_with_names_that_do_not_clash() {
        let dir = tempfile::tempdir().unwrap();
        let notebook = dir.path().join("My Notes.nxnb");
        let now = Local::now();
        let first = save_image(&notebook, b"x", "PNG", now).unwrap();
        let second = save_image(&notebook, b"y", "png", now).unwrap();
        assert!(first.starts_with("images/My-Notes-") && first.ends_with(".png"), "{first}");
        assert!(second.ends_with("-2.png"), "{second}");
        assert!(dir.path().join(&first).is_file() && dir.path().join(&second).is_file());
        assert!(save_image(&notebook, b"x", "exe", now).is_err());
        let source = dir.path().join("pic.JPG");
        fs::write(&source, b"z").unwrap();
        let third = import_image(&notebook, &source, now).unwrap();
        assert!(third.ends_with(".jpg") && dir.path().join(&third).is_file(), "{third}");
    }

    #[test]
    fn a_line_is_put_on_a_line_of_its_own() {
        assert_eq!(insert_line("", 0, "![](x)"), ("![](x)".to_string(), 6));
        assert_eq!(insert_line("ab", 1, "L"), ("a\nL\nb".to_string(), 4));
        assert_eq!(insert_line("a\n", 2, "L"), ("a\nL".to_string(), 3));
        assert_eq!(insert_line("é", 1, "L").0, "L\né", "not inside a character");
    }
}
