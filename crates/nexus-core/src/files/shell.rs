//! The shell road to a remote folder, for a server without SFTP: the
//! `ls -la` listing and what an F5 (whose login shell is tmsh) needs
//! (`lib/services/remote_session.dart`, the fallback of
//! `file_explorer_service.dart`). Text only; no connection here.

use std::collections::HashSet;

use std::sync::OnceLock;

use base64::Engine;
use regex::Regex;

use crate::files::entry::FileEntry;
use crate::files::local::remote_child;

/// What the probe command prints on a shell that runs commands.
pub const SHELL_MARKER: &str = "__NEXUS_SHELL_OK__";

/// The probe of a new connection.
pub fn probe_command() -> String {
    format!("echo {SHELL_MARKER}")
}

fn syntax_error() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^\s*Syntax Error:").expect("valid regex"))
}

/// `detectTmshShell`: what the probe printed is tmsh's when the marker is
/// not in it and a line begins `Syntax Error:`.
pub fn looks_like_tmsh(output: &str) -> bool {
    !output.contains(SHELL_MARKER) && syntax_error().is_match(output)
}

/// Whether tmsh refused the command it was given.
pub fn tmsh_refused(output: &str) -> bool {
    syntax_error().is_match(output)
}

/// The probe of bash through tmsh.
pub fn tmsh_probe_command() -> String {
    format!("run util bash -c \"echo {SHELL_MARKER}\"")
}

/// `command` as tmsh takes it: handed to bash in base64, so that nothing
/// in it is tmsh's to read.
pub fn tmsh_wrap(command: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(command.as_bytes());
    format!("run util bash -c \"echo {encoded} | base64 -d | bash\"")
}

/// As [`tmsh_wrap`], for a command that is sent bytes: bash reads its
/// commands from the pipe, so what the channel sends is kept for the
/// command as descriptor 3 (`cat <&3`). Nothing in it is tmsh's to read.
pub fn tmsh_wrap_stdin(command: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(command.as_bytes());
    format!("run util bash -c \"exec 3<&0; echo {encoded} | base64 -d | bash\"")
}

fn first_line(text: &str) -> &str {
    text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("")
}

/// The error of a tmsh user who may not run bash.
pub fn bash_denied(output: &str) -> String {
    let line = first_line(output);
    format!(
        "Bash access denied on this node: the tmsh user is not allowed to run \"run util bash\" ({}). \
         File transfer needs bash or SFTP access.",
        if line.is_empty() { "no output" } else { line }
    )
}

/// The error of a command tmsh refused after bash was allowed.
pub fn tmsh_rejected(output: &str) -> String {
    format!("tmsh shell rejected \"run util bash\" (bash access required): {}", first_line(output))
}

/// `text` as one word of a POSIX shell.
///
/// Dart writes `ls -la "<dir>"`, which lets a folder called `$(reboot)`
/// run on the server when it is opened. Single quotes let nothing through.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The listing command for `dir`. The `/` at the end makes `ls` list
/// the folder a link leads to (`/var/run`), where Dart lists the one
/// line of the link itself.
///
/// GNU `ls` is asked to escape the names (`-b`): printed raw, a name with a
/// line break in it reads as another file's. An `ls` without `-b` (busybox)
/// lists them as they are.
pub fn ls_command(dir: &str) -> String {
    let dir = dir.trim_end_matches('/');
    let dir = shell_quote(&format!("{dir}/"));
    format!(
        "if ls -db / >/dev/null 2>&1; then echo {ESCAPED}; LC_ALL=C TIME_STYLE=locale ls -lab {dir}; else ls -la {dir}; fi"
    )
}

/// The line that says the names below it are escaped.
const ESCAPED: &str = "__NEXUS_LSB__";

/// A name as `ls -b` wrote it, back to what it is. `ls` writes a byte it
/// will not print as three octal digits.
fn unescape(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes().peekable();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        let Some(next) = bytes.next() else {
            out.push(byte);
            break;
        };
        out.push(match next {
            b'a' => 7,
            b'b' => 8,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 11,
            b'f' => 12,
            b'r' => b'\r',
            b'0'..=b'7' => {
                let mut value = u32::from(next - b'0');
                for _ in 0..2 {
                    let Some(digit) = bytes.next_if(|b| (b'0'..=b'7').contains(b)) else { break };
                    value = value * 8 + u32::from(digit - b'0');
                }
                value as u8
            }
            other => other,
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What follows the first `count` fields of `line` and the one space after
/// them: a file name, with its own spaces as they are.
fn after_fields(line: &str, count: usize) -> Option<&str> {
    let mut rest = line;
    for _ in 0..count {
        rest = rest.trim_start_matches([' ', '\t']);
        rest = &rest[rest.find([' ', '\t'])?..];
    }
    rest.get(1..).filter(|name| !name.is_empty())
}

/// The entries in what `ls -la` printed for `dir`
/// (`file_explorer_service.dart:340-377`): a line is split at runs of
/// spaces; with fewer than nine parts it is no entry (`total 12`). The
/// first letter `d` makes a folder, the fifth part is the size, the sixth
/// to eighth the time as printed, and the rest the name. `.` and `..` are
/// left out.
///
/// The name of a link is shown with ` -> target`, as in Dart; its path is
/// the link's own. Spaces in a name are kept (Dart makes one of several),
/// so that a path never names another file than the row shows.
pub fn parse_ls(output: &str, dir: &str) -> Vec<FileEntry> {
    let mut entries = Vec::new();
    let mut escaped = false;
    // One path, one row: a second row for it would be a name that is not
    // really there.
    let mut seen = HashSet::new();
    for line in output.lines() {
        if line.trim() == ESCAPED {
            escaped = true;
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 9 {
            continue;
        }
        // A device has two numbers where a file has its size.
        let extra = usize::from(parts[0].starts_with(['c', 'b']) && parts[4].ends_with(','));
        let Some(name) = after_fields(line.trim_end_matches('\r'), 8 + extra) else { continue };
        if name == "." || name == ".." {
            continue;
        }
        let is_dir = parts[0].starts_with('d');
        let (real, target) = match name.split_once(" -> ") {
            Some((real, target)) if parts[0].starts_with('l') => (real, Some(target)),
            _ => (name, None),
        };
        let read = |text: &str| if escaped { unescape(text) } else { text.to_string() };
        let real = read(real);
        let path = remote_child(dir, &real);
        if !seen.insert(path.clone()) {
            continue;
        }
        let name = match target {
            Some(target) => format!("{real} -> {}", read(target)),
            None => real,
        };
        entries.push(FileEntry {
            path,
            name,
            is_dir,
            size: if is_dir || extra == 1 { 0 } else { parts[4].parse().unwrap_or(0) },
            modified: None,
            modified_text: Some(format!("{} {} {}", parts[5 + extra], parts[6 + extra], parts[7 + extra])),
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tmsh_is_known_by_a_syntax_error_and_no_marker() {
        assert!(looks_like_tmsh("Syntax Error: unexpected argument \"echo\"\n"));
        assert!(looks_like_tmsh("Last login: today\n   Syntax Error: \"echo\" unknown property\n"));
        assert!(!looks_like_tmsh("__NEXUS_SHELL_OK__\n"));
        // A banner that says the words and a shell that still ran the echo.
        assert!(!looks_like_tmsh("Syntax Error: see motd\n__NEXUS_SHELL_OK__\n"));
        // Not at the start of a line; and nothing at all.
        assert!(!looks_like_tmsh("bash: Syntax Error: no\n"));
        assert!(!looks_like_tmsh(""));
        assert_eq!(probe_command(), "echo __NEXUS_SHELL_OK__");
    }

    #[test]
    fn an_escaped_name_is_the_name_it_stands_for() {
        let out = "__NEXUS_LSB__\n\
            -rw-r--r-- 1 r r 1 Dec 12 14:30 app.conf\n\
            -rw-r--r-- 1 r r 1 Dec 12 14:30 app.conf\\nbackup\n\
            -rw-r--r-- 1 r r 1 Dec 12 14:30 a\\r\n\
            -rw-r--r-- 1 r r 1 Dec 12 14:30 \\ x\\ \n\
            -rw-r--r-- 1 r r 1 Dec 12 14:30 caf\\303\\251\\\\n\n\
            lrwxrwxrwx 1 r r 1 Dec 12 14:30 x\\ ->\\ y -> z\\ w\n";
        let entries = parse_ls(out, "/w");
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["/w/app.conf", "/w/app.conf\nbackup", "/w/a\r", "/w/ x ", "/w/caf\u{e9}\\n", "/w/x -> y"]);
        assert_eq!(entries[5].name, "x -> y -> z w");
    }

    #[test]
    fn a_path_is_listed_once() {
        // Without `-b` a line break in a name makes a second `app.conf`.
        let out = "-rw-r--r-- 1 r r 1 Dec 12 14:30 app.conf\n\
            -rw-r--r-- 1 r r 9 Dec 12 14:30 app.conf\nbackup\n";
        assert_eq!(parse_ls(out, "/w").len(), 1);
    }

    #[test]
    fn the_path_of_a_listed_name_is_the_files_own() {
        let out = "total 8\n\
            -rw-r--r--  1 root root   12 Dec 12  2024 a  b \n\
            lrwxrwxrwx  1 root root    7 Dec 12 14:30 current -> /opt/v2\n\
            -rw-r--r--  1 root root    1 Dec 12 14:30 not -> a link\n\
            crw-rw-rw-  1 root root 1,   3 Dec 12 14:30 null\n";
        let entries = parse_ls(out, "/w");
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["/w/a  b ", "/w/current", "/w/not -> a link", "/w/null"]);
        assert_eq!(entries[1].name, "current -> /opt/v2");
        assert_eq!(entries[3].modified_text.as_deref(), Some("Dec 12 14:30"));
    }

    #[test]
    fn a_command_goes_to_bash_through_tmsh_in_base64() {
        assert_eq!(tmsh_probe_command(), "run util bash -c \"echo __NEXUS_SHELL_OK__\"");
        // base64 of `ls -la '/var/log'`
        assert_eq!(tmsh_wrap("ls -la '/var/log'"), "run util bash -c \"echo bHMgLWxhICcvdmFyL2xvZyc= | base64 -d | bash\"");
        assert!(tmsh_refused("Syntax Error: \"bash\" is not allowed\n"));
        assert!(!tmsh_refused("total 0\n"));
    }

    #[test]
    fn the_two_errors_of_tmsh_are_darts() {
        assert_eq!(
            bash_denied("\nSyntax Error: unexpected argument \"bash\"\nmore\n"),
            "Bash access denied on this node: the tmsh user is not allowed to run \"run util bash\" \
             (Syntax Error: unexpected argument \"bash\"). File transfer needs bash or SFTP access."
        );
        assert_eq!(
            bash_denied("  \n"),
            "Bash access denied on this node: the tmsh user is not allowed to run \"run util bash\" \
             (no output). File transfer needs bash or SFTP access."
        );
        assert_eq!(
            tmsh_rejected("Syntax Error: no\nx"),
            "tmsh shell rejected \"run util bash\" (bash access required): Syntax Error: no"
        );
    }

    #[test]
    fn a_folder_name_is_one_word_of_the_shell_whatever_is_in_it() {
        let listed = |dir: &str| {
            let command = ls_command(dir);
            let (escaped, plain) = command.split_once("; else ls -la ").unwrap();
            let plain = plain.strip_suffix("; fi").unwrap();
            assert!(escaped.ends_with(&format!("ls -lab {plain}")), "{command}");
            plain.to_string()
        };
        assert_eq!(listed("/var/log"), "'/var/log/'");
        assert_eq!(listed("/var/log/"), "'/var/log/'");
        assert_eq!(listed("/"), "'/'");
        assert_eq!(listed("/a b/$(reboot)/\"x\"/`id`"), "'/a b/$(reboot)/\"x\"/`id`/'");
        assert_eq!(listed("/it's"), r"'/it'\''s/'");
    }

    #[test]
    fn ls_lines_are_read_as_dart_reads_them() {
        let output = "total 24\n\
            drwxr-xr-x  5 root root 4096 Dec 12 14:30 .\n\
            drwxr-xr-x 20 root root 4096 Dec  1 09:00 ..\n\
            drwxr-xr-x  2 root root 4096 Dec  5 09:03 conf.d\n\
            -rw-r--r--  1 root root  512 Jan  3  2025 my notes.txt\r\n\
            lrwxrwxrwx  1 root root   11 Dec 12 14:30 current -> /opt/v2\n\
            -rw-------  1 root root    x Dec 12 14:31 odd\n\
            ls: cannot open directory\n";
        let entries = parse_ls(output, "/etc");
        let seen: Vec<_> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.path.as_str(), e.is_dir, e.size, e.modified_text.as_deref().unwrap()))
            .collect();
        assert_eq!(
            seen,
            [
                ("conf.d", "/etc/conf.d", true, 0, "Dec 5 09:03"),
                ("my notes.txt", "/etc/my notes.txt", false, 512, "Jan 3 2025"),
                ("current -> /opt/v2", "/etc/current", false, 11, "Dec 12 14:30"),
                ("odd", "/etc/odd", false, 0, "Dec 12 14:31"),
            ]
        );
        assert!(entries.iter().all(|e| e.modified.is_none()));
        assert_eq!(parse_ls("-rw-r--r-- 1 r r 1 Dec 1 09:00 f\n", "/")[0].path, "/f");
        assert!(parse_ls("", "/").is_empty());
    }
}
