//! Archives for the File Explorer, the parts that need no disk and no
//! network: what a name says about an archive, the shell commands a node is
//! given, the reading of what the tools print, and the progress of a job
//! (`archive_commands.dart`, commit eec7d17).
//!
//! The commands differ from Dart's in one thing: the tool writes to a part
//! file (`<name>.<pid>-<n>.nexus-part`) and `mv` puts it at its name only
//! after the tool ended with 0, so a run that is killed or loses its
//! connection leaves no archive that looks whole.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;

use crate::files::shell::shell_quote;

/// What the File Explorer writes when it compresses (the Settings choice).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    TarGz,
    Zip,
}

impl ArchiveFormat {
    /// The name stored in `settings.yaml` (`tarGz`, `zip`).
    pub fn name(self) -> &'static str {
        match self {
            Self::TarGz => "tarGz",
            Self::Zip => "zip",
        }
    }

    /// The stored name, or `TarGz` for any other text (as Dart's default).
    pub fn from_name(name: &str) -> Self {
        if name == "zip" { Self::Zip } else { Self::TarGz }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TarGz => "tar.gz",
            Self::Zip => "zip",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::TarGz => ".tar.gz",
            Self::Zip => ".zip",
        }
    }
}

/// The archives Extract reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    TarGz,
    Tar,
    TarBz2,
    TarXz,
    Zip,
}

/// Longest first only where one suffix ends another (`.tar.gz` and `.gz`
/// are not both here, so the order does not matter, but it is kept as Dart's).
const SUFFIXES: [(&str, ArchiveKind); 9] = [
    (".tar.gz", ArchiveKind::TarGz),
    (".tgz", ArchiveKind::TarGz),
    (".tar.bz2", ArchiveKind::TarBz2),
    (".tbz2", ArchiveKind::TarBz2),
    (".tbz", ArchiveKind::TarBz2),
    (".tar.xz", ArchiveKind::TarXz),
    (".txz", ArchiveKind::TarXz),
    (".tar", ArchiveKind::Tar),
    (".zip", ArchiveKind::Zip),
];

/// The suffix that makes `file_name` an archive name: the whole name is not
/// the suffix (`.zip` alone is a hidden file, not an archive).
fn matching_suffix(file_name: &str) -> Option<(&'static str, ArchiveKind)> {
    let lower = file_name.to_ascii_lowercase();
    SUFFIXES.iter().copied().find(|(suffix, _)| lower.len() > suffix.len() && lower.ends_with(suffix))
}

pub fn archive_kind_of(file_name: &str) -> Option<ArchiveKind> {
    matching_suffix(file_name).map(|(_, kind)| kind)
}

/// `file_name` without its archive suffix: the name of the folder Extract
/// proposes. `extracted` for a name that is no archive name.
pub fn archive_base_name(file_name: &str) -> String {
    match matching_suffix(file_name) {
        // The suffix is ASCII, so the cut is at a character boundary.
        Some((suffix, _)) => file_name[..file_name.len() - suffix.len()].to_string(),
        None => "extracted".to_string(),
    }
}

/// `name` if it is not in `existing`, else `name (2)`, `name (3)`, ...
/// (the suffix after the number: `name (2).tar.gz`).
pub fn unique_name(name: &str, existing: &HashSet<String>, suffix: &str) -> String {
    if !existing.contains(&format!("{name}{suffix}")) {
        return format!("{name}{suffix}");
    }
    let mut n = 2;
    while existing.contains(&format!("{name} ({n}){suffix}")) {
        n += 1;
    }
    format!("{name} ({n}){suffix}")
}

/// One thing to archive.
#[derive(Clone, Debug)]
pub struct ArchiveSource {
    pub name: String,
    pub is_dir: bool,
}

/// The name Compress proposes: the item's own name without its last
/// extension (a folder's whole), or for several items the folder they are
/// in (`archive` at a root); unique among `existing`.
pub fn default_archive_name(sources: &[ArchiveSource], current_dir_name: &str, format: ArchiveFormat, existing: &HashSet<String>) -> String {
    let base = match sources {
        [only] => match only.name.rfind('.') {
            Some(dot) if !only.is_dir && dot > 0 => only.name[..dot].to_string(),
            _ => only.name.clone(),
        },
        _ if current_dir_name.is_empty() => "archive".to_string(),
        _ => current_dir_name.to_string(),
    };
    unique_name(&base, existing, format.extension())
}

/// A name that would read as an option to tar or zip gets `./` in front.
fn safe_operand(name: &str) -> String {
    if name.starts_with('-') { format!("./{name}") } else { name.to_string() }
}

fn operands(names: &[String]) -> String {
    names.iter().map(|n| shell_quote(&safe_operand(n))).collect::<Vec<_>>().join(" ")
}

/// What GNU tar prints at each checkpoint.
pub const TAR_CHECKPOINT_MARKER: &str = "__NEXUS_CP__";

/// GNU tar's default record: 20 blocks of 512 bytes.
pub const TAR_RECORD_BYTES: u64 = 10240;

/// Records between checkpoints so that a run of `total_bytes` reports about
/// 200 times, and not oftener than every ~100 KB.
pub fn tar_checkpoint_records(total_bytes: u64) -> u64 {
    (total_bytes / TAR_RECORD_BYTES / 200).max(10)
}

/// The program a command needs, for "is not installed".
pub fn compress_tool(format: ArchiveFormat) -> &'static str {
    if format == ArchiveFormat::Zip { "zip" } else { "tar" }
}

pub fn extract_tool(kind: ArchiveKind) -> &'static str {
    if kind == ArchiveKind::Zip { "unzip" } else { "tar" }
}

/// The command that archives `names` (relative to `dir`) as `archive_name`
/// in `dir`, through the part file `part` (a name in `dir`). It refuses a
/// name that is taken, before and after the tool ran. `verbose` makes the
/// tool print an entry a line; `checkpoint_records` (tar.gz, GNU tar) also
/// prints the checkpoint marker every that many records.
pub fn compress_command(
    dir: &str,
    names: &[String],
    archive_name: &str,
    part: &str,
    format: ArchiveFormat,
    verbose: bool,
    checkpoint_records: Option<u64>,
) -> String {
    let operands = operands(names);
    let (archive, part, part_arg) = (shell_quote(archive_name), shell_quote(part), shell_quote(&safe_operand(part)));
    let taken = format!("echo {}; exit 1", shell_quote(&format!("'{archive_name}' already exists.")));
    let checkpoint = match checkpoint_records {
        Some(n) => format!(" --checkpoint={n} --checkpoint-action=echo={TAR_CHECKPOINT_MARKER}"),
        None => String::new(),
    };
    // A pipe makes stdout block-buffered; stdbuf (GNU coreutils) makes it
    // line-buffered so that the entry lines come as they happen.
    let sb = if verbose { "$sb " } else { "" };
    let v = if verbose { "v" } else { "" };
    let tool = match format {
        ArchiveFormat::TarGz if checkpoint.is_empty() => format!("{sb}tar -cz{v}f {part_arg} {operands}"),
        ArchiveFormat::TarGz => format!("{sb}tar -cz{v}{checkpoint} -f {part_arg} {operands}"),
        // zip reads a name that starts with - as an option.
        ArchiveFormat::Zip => format!("{sb}zip -r{} {part_arg} {operands}", if verbose { "" } else { " -q" }),
    };
    let prelude = if verbose { "sb=; command -v stdbuf >/dev/null 2>&1 && sb='stdbuf -oL'; " } else { "" };
    format!(
        "{prelude}cd {dir} || exit 1; if [ -e {archive} ] || [ -L {archive} ]; then {taken}; fi; \
         {tool} || {{ rc=$?; rm -f {part}; exit $rc; }}; \
         if [ -e {archive} ] || [ -L {archive} ]; then rm -f {part}; {taken}; fi; \
         mv -- {part} {archive} || {{ rc=$?; rm -f {part}; exit $rc; }}",
        dir = shell_quote(dir),
    )
}

/// The command that unpacks `archive_path` into the new folder `dest_dir`.
/// `mkdir` without `-p` refuses a folder that exists, so the clean-up on
/// failure only removes what this command made.
pub fn extract_command(archive_path: &str, dest_dir: &str, kind: ArchiveKind, verbose: bool) -> String {
    let (archive, dest) = (shell_quote(archive_path), shell_quote(dest_dir));
    let v = if verbose { "v" } else { "" };
    let tool = match kind {
        ArchiveKind::TarGz => format!("tar -xz{v}f {archive} -C {dest}"),
        ArchiveKind::Tar => format!("tar -x{v}f {archive} -C {dest}"),
        ArchiveKind::TarBz2 => format!("tar -xj{v}f {archive} -C {dest}"),
        ArchiveKind::TarXz => format!("tar -xJ{v}f {archive} -C {dest}"),
        ArchiveKind::Zip => format!("unzip{} -o {archive} -d {dest}", if verbose { "" } else { " -q" }),
    };
    format!("mkdir -- {dest} || exit 1; {tool} || {{ rc=$?; rm -rf -- {dest}; exit $rc; }}")
}

/// The command that prints how many entries `names` of `dir` hold
/// (`entries N`), their size (`bytes N`) and, with `probe_checkpoint`, a
/// line `checkpoint` when tar has `--checkpoint-action` (GNU tar; busybox
/// has not).
pub fn stats_command(dir: &str, names: &[String], probe_checkpoint: bool) -> String {
    let operands = operands(names);
    let probe = if probe_checkpoint { "; tar --help 2>/dev/null | grep -q -e --checkpoint-action && echo checkpoint" } else { "" };
    format!(
        "cd {} || exit 1; echo \"entries $(find {operands} 2>/dev/null | wc -l)\"; \
         echo \"bytes $(du -sbc {operands} 2>/dev/null | tail -n 1 | cut -f1)\"{probe}",
        shell_quote(dir)
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteStats {
    pub entries: Option<u64>,
    pub bytes: Option<u64>,
    pub tar_checkpoint: bool,
}

/// What `stats_command` printed; a missing or zero value is `None`.
pub fn parse_stats(output: &str) -> RemoteStats {
    let positive = |text: &str| text.trim().parse::<u64>().ok().filter(|n| *n > 0);
    let mut stats = RemoteStats::default();
    for line in output.lines().map(str::trim) {
        if let Some(n) = line.strip_prefix("entries ") {
            stats.entries = positive(n);
        } else if let Some(n) = line.strip_prefix("bytes ") {
            stats.bytes = positive(n);
        } else if line == "checkpoint" {
            stats.tar_checkpoint = true;
        }
    }
    stats
}

/// How far a job has got.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub entries_done: u64,
    pub entries_total: Option<u64>,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    /// The entry the tool reported last.
    pub current: String,
}

impl Progress {
    /// 0.0 to 1.0, by bytes when they are known, else by entries; `None`
    /// when neither total is known.
    pub fn fraction(&self) -> Option<f64> {
        if let Some(total) = self.bytes_total.filter(|t| *t > 0) {
            return Some((self.bytes_done as f64 / total as f64).clamp(0.0, 1.0));
        }
        let total = self.entries_total.filter(|t| *t > 0)?;
        Some((self.entries_done as f64 / total as f64).clamp(0.0, 1.0))
    }
}

fn tool_message() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\S*(tar|zip|unzip)(\.exe)?: ").expect("a fixed pattern"))
}

fn zip_note() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r" \((deflated|stored|in=).*\)$").expect("a fixed pattern"))
}

/// Whether a line is a message of the tool itself (`tar: ...`).
pub fn is_tool_message(line: &str) -> bool {
    tool_message().is_match(line)
}

/// The entry path in a line of verbose tar, bsdtar, zip or unzip, with `/`
/// and no trailing `/`; `None` for a line that names none (a message, the
/// `Archive:` banner, a blank). bsdtar puts `a ` (create) or `x ` (extract)
/// in front: say `bsdtar` so a GNU tar entry called `a b` is not cut.
pub fn parse_verbose_line(line: &str, bsdtar: bool) -> Option<String> {
    let mut entry = line.trim_end().to_string();
    if entry.trim().is_empty() || is_tool_message(&entry) || entry.starts_with("Archive:  ") {
        return None;
    }
    let trimmed = entry.trim_start().to_string();
    let zip_prefix = ["adding: ", "inflating: ", "extracting: ", "creating: "].into_iter().find(|p| trimmed.starts_with(p));
    if let Some(prefix) = zip_prefix {
        entry = zip_note().replace(&trimmed[prefix.len()..], "").trim().to_string();
    } else if bsdtar && (entry.starts_with("a ") || entry.starts_with("x ")) {
        entry = entry[2..].to_string();
    }
    let mut entry = entry.replace('\\', "/");
    while let Some(rest) = entry.strip_prefix("./") {
        entry = rest.to_string();
    }
    while entry.len() > 1 && entry.ends_with('/') {
        entry.pop();
    }
    (!entry.is_empty()).then_some(entry)
}

/// Turns the lines a tool prints into `Progress`. With `sizes` (entry path
/// to bytes) it is weighted by size; with `checkpoint_bytes` the bytes come
/// from the checkpoint lines instead, each worth that many, and the last 1%
/// is held back until `finish` (the estimate can run ahead).
pub struct ProgressTracker<F: FnMut(Progress)> {
    on_progress: F,
    sizes: Option<HashMap<String, u64>>,
    entries_total: Option<u64>,
    bytes_total: Option<u64>,
    checkpoint_bytes: u64,
    bsdtar: bool,
    entries: u64,
    bytes: u64,
    current: String,
}

impl<F: FnMut(Progress)> ProgressTracker<F> {
    pub fn new(on_progress: F) -> Self {
        Self {
            on_progress,
            sizes: None,
            entries_total: None,
            bytes_total: None,
            checkpoint_bytes: 0,
            bsdtar: false,
            entries: 0,
            bytes: 0,
            current: String::new(),
        }
    }

    /// Entry sizes: the totals come from them unless given.
    pub fn sizes(mut self, sizes: HashMap<String, u64>) -> Self {
        self.entries_total = self.entries_total.or(Some(sizes.len() as u64));
        self.bytes_total = self.bytes_total.or(Some(sizes.values().sum()));
        self.sizes = Some(sizes);
        self
    }

    pub fn entries_total(mut self, total: Option<u64>) -> Self {
        self.entries_total = total;
        self
    }

    pub fn bytes_total(mut self, total: Option<u64>) -> Self {
        self.bytes_total = total;
        self
    }

    pub fn checkpoints(mut self, bytes_each: u64) -> Self {
        self.checkpoint_bytes = bytes_each;
        self
    }

    pub fn bsdtar(mut self, bsdtar: bool) -> Self {
        self.bsdtar = bsdtar;
        self
    }

    /// The totals, when they are learnt after the tracker was made.
    pub fn set_totals(&mut self, entries: Option<u64>, bytes: Option<u64>) {
        self.entries_total = entries;
        self.bytes_total = bytes;
    }

    pub fn start(&mut self) {
        (self.on_progress)(Progress { entries_total: self.entries_total, bytes_total: self.bytes_total, ..Progress::default() });
    }

    pub fn add_line(&mut self, line: &str) {
        if self.checkpoint_bytes > 0 && line.contains(TAR_CHECKPOINT_MARKER) {
            self.bytes += self.checkpoint_bytes;
            self.report();
            return;
        }
        let Some(entry) = parse_verbose_line(line, self.bsdtar) else { return };
        self.entries += 1;
        if self.checkpoint_bytes == 0 {
            self.bytes += self.sizes.as_ref().and_then(|s| s.get(&entry)).copied().unwrap_or(0);
        }
        self.current = entry;
        self.report();
    }

    /// An entry done, from a tool that is not read line by line.
    pub fn add_entry(&mut self, entry: &str, bytes: u64) {
        self.entries += 1;
        self.bytes += bytes;
        self.current = entry.to_string();
        self.report();
    }

    fn report(&mut self) {
        let cap = match self.bytes_total {
            None => 0,
            Some(total) if self.checkpoint_bytes > 0 => (total as f64 * 0.99).floor() as u64,
            Some(total) => total,
        };
        let progress = Progress {
            entries_done: self.entries_total.map_or(self.entries, |t| self.entries.min(t)),
            entries_total: self.entries_total,
            bytes_done: if self.bytes_total.is_some() { self.bytes.min(cap) } else { 0 },
            bytes_total: self.bytes_total,
            current: self.current.clone(),
        };
        (self.on_progress)(progress);
    }

    pub fn finish(&mut self) {
        (self.on_progress)(Progress {
            entries_done: self.entries_total.unwrap_or(self.entries),
            entries_total: Some(self.entries_total.unwrap_or(self.entries)),
            bytes_done: self.bytes_total.unwrap_or(0),
            bytes_total: self.bytes_total,
            current: String::new(),
        });
    }
}

/// What is said of a command that failed: the tool is not there, or what
/// it printed, or its status.
pub fn describe_failure(status: Option<u32>, output: &str, tool: &str) -> String {
    let missing = status == Some(127)
        || Regex::new(&format!("{}: (command )?not found", regex::escape(tool))).map(|re| re.is_match(output)).unwrap_or(false);
    if missing {
        return format!("'{tool}' is not installed on this node.");
    }
    let output = output.trim();
    if !output.is_empty() {
        return output.to_string();
    }
    match status {
        None => "the command did not finish".to_string(),
        Some(code) => format!("exit code {code}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn src(name: &str, is_dir: bool) -> ArchiveSource {
        ArchiveSource { name: name.into(), is_dir }
    }

    #[test]
    fn a_suffix_makes_an_archive_name_and_a_suffix_alone_does_not() {
        assert_eq!(archive_kind_of("a.tar.gz"), Some(ArchiveKind::TarGz));
        assert_eq!(archive_kind_of("a.TGZ"), Some(ArchiveKind::TarGz));
        assert_eq!(archive_kind_of("a.tbz"), Some(ArchiveKind::TarBz2));
        assert_eq!(archive_kind_of("a.tar.XZ"), Some(ArchiveKind::TarXz));
        assert_eq!(archive_kind_of("a.tar"), Some(ArchiveKind::Tar));
        assert_eq!(archive_kind_of("a.ZIP"), Some(ArchiveKind::Zip));
        assert_eq!(archive_kind_of("a.gz"), None);
        assert_eq!(archive_kind_of(".zip"), None);
        assert_eq!(archive_kind_of("zip"), None);
        assert_eq!(archive_kind_of("é.zip"), Some(ArchiveKind::Zip));
    }

    #[test]
    fn the_base_name_loses_only_the_suffix() {
        assert_eq!(archive_base_name("data.tar.gz"), "data");
        assert_eq!(archive_base_name("My Data.TAR.GZ"), "My Data");
        assert_eq!(archive_base_name("a.b.zip"), "a.b");
        assert_eq!(archive_base_name("plain.txt"), "extracted");
        assert_eq!(archive_base_name("é.zip"), "é");
    }

    #[test]
    fn a_taken_name_gets_a_number_before_the_suffix() {
        assert_eq!(unique_name("a", &set(&[]), ".zip"), "a.zip");
        assert_eq!(unique_name("a", &set(&["a.zip"]), ".zip"), "a (2).zip");
        assert_eq!(unique_name("a", &set(&["a.zip", "a (2).zip"]), ".zip"), "a (3).zip");
        assert_eq!(unique_name("a", &set(&["a"]), ""), "a (2)");
    }

    #[test]
    fn the_proposed_archive_name_follows_the_items() {
        let none = set(&[]);
        let f = ArchiveFormat::TarGz;
        assert_eq!(default_archive_name(&[src("notes.txt", false)], "work", f, &none), "notes.tar.gz");
        assert_eq!(default_archive_name(&[src("v1.2", true)], "work", f, &none), "v1.2.tar.gz");
        assert_eq!(default_archive_name(&[src(".bashrc", false)], "work", f, &none), ".bashrc.tar.gz");
        assert_eq!(default_archive_name(&[src("a", false), src("b", false)], "work", f, &none), "work.tar.gz");
        assert_eq!(default_archive_name(&[src("a", false), src("b", false)], "", f, &none), "archive.tar.gz");
        assert_eq!(default_archive_name(&[src("a.txt", false)], "w", ArchiveFormat::Zip, &set(&["a.zip"])), "a (2).zip");
    }

    #[test]
    fn the_format_is_stored_by_name_and_unknown_reads_as_tar_gz() {
        assert_eq!(ArchiveFormat::from_name("zip"), ArchiveFormat::Zip);
        assert_eq!(ArchiveFormat::from_name("tarGz"), ArchiveFormat::TarGz);
        assert_eq!(ArchiveFormat::from_name("rar"), ArchiveFormat::TarGz);
        assert_eq!(ArchiveFormat::from_name(ArchiveFormat::Zip.name()), ArchiveFormat::Zip);
        assert_eq!((ArchiveFormat::TarGz.label(), ArchiveFormat::TarGz.extension()), ("tar.gz", ".tar.gz"));
    }

    #[test]
    fn the_checkpoint_records_keep_the_reports_to_about_two_hundred() {
        assert_eq!(tar_checkpoint_records(0), 10);
        assert_eq!(tar_checkpoint_records(10 * 1024 * 1024), 10);
        assert_eq!(tar_checkpoint_records(2_048_000_000), 2_048_000_000 / 10240 / 200);
    }

    #[test]
    fn the_compress_command_goes_through_a_part_file_and_quotes_every_name() {
        let names = vec!["a b".to_string(), "it's".to_string(), "-rf".to_string(), "x$(id)".to_string()];
        let c = compress_command("/home/u/my dir", &names, "o.tar.gz", "o.tar.gz.1-0.nexus-part", ArchiveFormat::TarGz, false, None);
        assert!(c.starts_with("cd '/home/u/my dir' || exit 1; if [ -e 'o.tar.gz' ] || [ -L 'o.tar.gz' ]; then echo "), "{c}");
        assert!(c.contains("tar -czf 'o.tar.gz.1-0.nexus-part' 'a b' 'it'\\''s' './-rf' 'x$(id)'"), "{c}");
        assert!(c.contains("|| { rc=$?; rm -f 'o.tar.gz.1-0.nexus-part'; exit $rc; }"), "{c}");
        assert!(c.ends_with("mv -- 'o.tar.gz.1-0.nexus-part' 'o.tar.gz' || { rc=$?; rm -f 'o.tar.gz.1-0.nexus-part'; exit $rc; }"), "{c}");
        // The "taken" text is one quoted word, whatever the name holds.
        let quoted = compress_command("/d", &names, "it's.zip", "p", ArchiveFormat::Zip, false, None);
        assert!(quoted.contains("echo ''\\''it'\\''s.zip'\\'' already exists.'"), "{quoted}");
    }

    #[test]
    fn the_verbose_compress_command_uses_stdbuf_checkpoints_and_zip_flags() {
        let names = vec!["d".to_string()];
        let c = compress_command("/d", &names, "o.tar.gz", "p", ArchiveFormat::TarGz, true, Some(25));
        assert!(c.starts_with("sb=; command -v stdbuf >/dev/null 2>&1 && sb='stdbuf -oL'; cd '/d'"), "{c}");
        assert!(c.contains("$sb tar -czv --checkpoint=25 --checkpoint-action=echo=__NEXUS_CP__ -f 'p' 'd'"), "{c}");
        let v = compress_command("/d", &names, "o.tar.gz", "p", ArchiveFormat::TarGz, true, None);
        assert!(v.contains("$sb tar -czvf 'p' 'd'"), "{v}");
        let z = compress_command("/d", &names, "o.zip", "p", ArchiveFormat::Zip, false, None);
        assert!(z.contains("zip -r -q 'p' 'd'"), "{z}");
        let dash = compress_command("/d", &names, "-o.zip", "-o.zip.1-0.nexus-part", ArchiveFormat::Zip, false, None);
        assert!(dash.contains("zip -r -q './-o.zip.1-0.nexus-part' 'd'"), "{dash}");
        assert!(dash.contains("mv -- '-o.zip.1-0.nexus-part' '-o.zip'"), "{dash}");
        let zv = compress_command("/d", &names, "o.zip", "p", ArchiveFormat::Zip, true, None);
        assert!(zv.contains("$sb zip -r 'p' 'd'"), "{zv}");
    }

    #[test]
    fn the_extract_command_makes_the_folder_and_removes_only_it_on_failure() {
        let c = extract_command("/a/b c.tar.gz", "/a/out dir", ArchiveKind::TarGz, false);
        assert_eq!(
            c,
            "mkdir -- '/a/out dir' || exit 1; tar -xzf '/a/b c.tar.gz' -C '/a/out dir' || { rc=$?; rm -rf -- '/a/out dir'; exit $rc; }"
        );
        assert!(extract_command("/a.tar", "/o", ArchiveKind::Tar, true).contains("tar -xvf '/a.tar' -C '/o'"));
        assert!(extract_command("/a.tbz", "/o", ArchiveKind::TarBz2, false).contains("tar -xjf"));
        assert!(extract_command("/a.txz", "/o", ArchiveKind::TarXz, true).contains("tar -xJvf"));
        assert!(extract_command("/a.zip", "/o", ArchiveKind::Zip, false).contains("unzip -q -o '/a.zip' -d '/o'"));
        assert!(extract_command("/a.zip", "/o", ArchiveKind::Zip, true).contains("unzip -o '/a.zip' -d '/o'"));
    }

    #[test]
    fn the_stats_are_asked_and_read_back() {
        let c = stats_command("/d", &["a".to_string(), "-b".to_string()], true);
        assert!(c.starts_with("cd '/d' || exit 1; echo \"entries $(find 'a' './-b' 2>/dev/null | wc -l)\""), "{c}");
        assert!(c.ends_with("grep -q -e --checkpoint-action && echo checkpoint"), "{c}");
        assert!(!stats_command("/d", &["a".to_string()], false).contains("checkpoint"));
        assert_eq!(parse_stats("entries 12\nbytes 3400\ncheckpoint\n"), RemoteStats { entries: Some(12), bytes: Some(3400), tar_checkpoint: true });
        assert_eq!(parse_stats("entries 0\nbytes \n"), RemoteStats::default());
        assert_eq!(parse_stats("garbage"), RemoteStats::default());
    }

    #[test]
    fn verbose_lines_of_every_tool_give_the_entry() {
        let gnu = |l| parse_verbose_line(l, false);
        assert_eq!(gnu("dir/file.txt\n"), Some("dir/file.txt".into()));
        assert_eq!(gnu("./dir/"), Some("dir".into()));
        assert_eq!(gnu("a b"), Some("a b".into()));
        assert_eq!(gnu("  adding: d/f.txt (deflated 12%)"), Some("d/f.txt".into()));
        assert_eq!(gnu("  adding: d/ (stored 0%)"), Some("d".into()));
        assert_eq!(gnu("  inflating: d/f.txt"), Some("d/f.txt".into()));
        assert_eq!(gnu("   creating: d/"), Some("d".into()));
        assert_eq!(gnu("extracting: d/f"), Some("d/f".into()));
        assert_eq!(gnu("Archive:  /x/a.zip"), None);
        assert_eq!(gnu("tar: Removing leading `/' from member names"), None);
        assert_eq!(gnu("C:\\Windows\\System32\\tar.exe: Cannot open"), None);
        assert_eq!(gnu(""), None);
        assert_eq!(gnu("   "), None);
        assert_eq!(gnu("d\\sub\\f"), Some("d/sub/f".into()));
        let bsd = |l| parse_verbose_line(l, true);
        assert_eq!(bsd("a dir/f.txt"), Some("dir/f.txt".into()));
        assert_eq!(bsd("x dir/f.txt"), Some("dir/f.txt".into()));
        assert_eq!(bsd("dir/f.txt"), Some("dir/f.txt".into()));
    }

    #[allow(clippy::let_and_return)]
    fn run(tracker: impl FnOnce(Box<dyn FnMut(Progress)>) -> ProgressTracker<Box<dyn FnMut(Progress)>>, lines: &[&str]) -> Vec<Progress> {
        use std::cell::RefCell;
        use std::rc::Rc;
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = seen.clone();
        let mut t = tracker(Box::new(move |p| sink.borrow_mut().push(p)));
        t.start();
        for line in lines {
            t.add_line(line);
        }
        t.finish();
        let out = seen.borrow().clone();
        out
    }

    #[test]
    fn progress_by_size_reaches_the_end_and_never_passes_it() {
        let sizes: HashMap<String, u64> = [("a".to_string(), 100), ("d".to_string(), 0), ("d/b".to_string(), 300)].into();
        let seen = run(|f| ProgressTracker::new(f).sizes(sizes), &["a", "d/", "d/b", "d/b", "tar: noise"]);
        assert_eq!(seen[0], Progress { entries_total: Some(3), bytes_total: Some(400), ..Progress::default() });
        assert_eq!((seen[1].bytes_done, seen[1].entries_done, seen[1].current.as_str()), (100, 1, "a"));
        assert_eq!(seen[1].fraction(), Some(0.25));
        // An entry reported twice does not pass the totals.
        let last_line = &seen[seen.len() - 2];
        assert_eq!((last_line.bytes_done, last_line.entries_done), (400, 3));
        assert_eq!(last_line.fraction(), Some(1.0));
        let end = seen.last().unwrap();
        assert_eq!((end.bytes_done, end.entries_done, end.entries_total), (400, 3, Some(3)));
    }

    #[test]
    fn progress_by_entries_when_sizes_are_unknown_and_none_when_nothing_is() {
        let seen = run(|f| ProgressTracker::new(f).entries_total(Some(4)), &["a", "b"]);
        assert_eq!(seen[2].fraction(), Some(0.5));
        let unknown = run(ProgressTracker::new, &["a", "b"]);
        assert_eq!(unknown[2].fraction(), None);
        assert_eq!(unknown[2].entries_done, 2);
        assert_eq!(unknown.last().unwrap().entries_total, Some(2));
        assert_eq!(Progress::default().fraction(), None);
        assert_eq!(Progress { bytes_total: Some(0), entries_total: Some(0), ..Progress::default() }.fraction(), None);
    }

    #[test]
    fn checkpoints_count_bytes_and_hold_back_the_last_percent_until_the_end() {
        let lines = ["f1", "__NEXUS_CP__", "__NEXUS_CP__", "__NEXUS_CP__", "__NEXUS_CP__"];
        let seen = run(|f| ProgressTracker::new(f).bytes_total(Some(1000)).checkpoints(400).entries_total(Some(1)), &lines);
        // Entry lines do not add bytes when checkpoints do.
        assert_eq!(seen[1].bytes_done, 0);
        assert_eq!(seen[2].bytes_done, 400);
        assert_eq!(seen[3].bytes_done, 800);
        // Past the total: held at 99%.
        assert_eq!(seen[4].bytes_done, 990);
        assert_eq!(seen[5].bytes_done, 990);
        assert!(seen[5].fraction().unwrap() < 1.0);
        assert_eq!(seen.last().unwrap().fraction(), Some(1.0));
    }

    #[test]
    fn a_failed_command_says_what_the_tool_said() {
        assert_eq!(describe_failure(Some(127), "", "zip"), "'zip' is not installed on this node.");
        assert_eq!(describe_failure(Some(2), "sh: zip: command not found", "zip"), "'zip' is not installed on this node.");
        assert_eq!(describe_failure(Some(1), " tar: x: Cannot open\n", "tar"), "tar: x: Cannot open");
        assert_eq!(describe_failure(Some(3), "", "tar"), "exit code 3");
        assert_eq!(describe_failure(None, "", "tar"), "the command did not finish");
        assert_eq!(compress_tool(ArchiveFormat::Zip), "zip");
        assert_eq!(compress_tool(ArchiveFormat::TarGz), "tar");
        assert_eq!((extract_tool(ArchiveKind::Zip), extract_tool(ArchiveKind::TarXz)), ("unzip", "tar"));
    }
}
