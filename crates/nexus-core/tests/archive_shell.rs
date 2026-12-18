//! The commands a node is given, run by a real `sh` and a real `tar` in a
//! temp folder: a name with a space, a quote and a leading `-`, the part
//! file, a name that is taken, a tool that fails. Skipped (with a message)
//! when there is no `sh` or `tar` on this machine.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nexus_core::files::archive::{ArchiveFormat, ArchiveKind, compress_command, extract_command};

fn sh(dir: &Path, script: &str) -> Option<(i32, String)> {
    let out = Command::new("sh").arg("-c").arg(script).current_dir(dir).output().ok()?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Some((out.status.code().unwrap_or(-1), text))
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nexus-archive-shell-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn available(dir: &Path) -> bool {
    let ok = sh(dir, "tar --version >/dev/null 2>&1").is_some_and(|(code, _)| code == 0);
    if !ok {
        eprintln!("skipped: no sh and tar on this machine");
    }
    ok
}

/// The command as it runs on a node: in a subshell, so that its `exit` ends only it.
fn run(dir: &Path, command: &str) -> (i32, String) {
    sh(dir, &format!("( {command} ) 2>&1")).unwrap()
}

fn parts(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".nexus-part")).collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| n.to_string()).collect()
}

#[test]
fn a_tar_gz_with_hard_names_round_trips_and_leaves_no_part() {
    let dir = temp("round");
    if !available(&dir) {
        return;
    }
    fs::write(dir.join("a b"), b"one").unwrap();
    fs::write(dir.join("it's"), b"two").unwrap();
    fs::write(dir.join("-rf"), b"three").unwrap();
    fs::create_dir(dir.join("d")).unwrap();
    fs::write(dir.join("d").join("x"), b"four").unwrap();
    for verbose in [false, true] {
        let archive = if verbose { "v.tar.gz" } else { "p.tar.gz" };
        let command = compress_command(".", &names(&["a b", "it's", "-rf", "d"]), archive, &format!("{archive}.1-0.nexus-part"), ArchiveFormat::TarGz, verbose, None);
        let (code, out) = run(&dir, &command);
        assert_eq!(code, 0, "{out}");
        if verbose {
            for entry in ["a b", "it's", "-rf", "d/x"] {
                assert!(out.lines().any(|l| l.trim_start_matches("./") == entry), "{entry} in {out:?}");
            }
        }
        assert!(dir.join(archive).is_file() && parts(&dir).is_empty());
        let into = if verbose { "out v" } else { "out p" };
        let (code, out) = run(&dir, &extract_command(archive, into, ArchiveKind::TarGz, verbose));
        assert_eq!(code, 0, "{out}");
        assert_eq!(fs::read(dir.join(into).join("a b")).unwrap(), b"one");
        assert_eq!(fs::read(dir.join(into).join("it's")).unwrap(), b"two");
        assert_eq!(fs::read(dir.join(into).join("-rf")).unwrap(), b"three");
        assert_eq!(fs::read(dir.join(into).join("d").join("x")).unwrap(), b"four");
    }
}

#[test]
fn a_taken_name_is_refused_before_and_nothing_is_written() {
    let dir = temp("taken");
    if !available(&dir) {
        return;
    }
    fs::write(dir.join("f"), b"x").unwrap();
    fs::write(dir.join("o.tar.gz"), b"mine").unwrap();
    let (code, out) = run(&dir, &compress_command(".", &names(&["f"]), "o.tar.gz", "o.tar.gz.1-0.nexus-part", ArchiveFormat::TarGz, false, None));
    assert_eq!(code, 1);
    assert!(out.contains("'o.tar.gz' already exists."), "{out}");
    assert_eq!(fs::read(dir.join("o.tar.gz")).unwrap(), b"mine");
    assert!(parts(&dir).is_empty());
}

#[test]
fn a_failing_tool_leaves_no_part_and_no_archive() {
    let dir = temp("fail");
    if !available(&dir) {
        return;
    }
    fs::write(dir.join("f"), b"x").unwrap();
    let (code, out) = run(&dir, &compress_command(".", &names(&["f", "missing"]), "o.tar.gz", "o.tar.gz.1-0.nexus-part", ArchiveFormat::TarGz, false, None));
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("missing"), "{out}");
    assert!(!dir.join("o.tar.gz").exists() && parts(&dir).is_empty());
}

#[test]
fn an_extract_removes_only_the_folder_it_made() {
    let dir = temp("extract");
    if !available(&dir) {
        return;
    }
    fs::write(dir.join("bad.tar.gz"), b"not an archive").unwrap();
    // The folder is new: one that exists is refused and left as it is.
    fs::create_dir(dir.join("there")).unwrap();
    fs::write(dir.join("there").join("keep"), b"keep").unwrap();
    let (code, out) = run(&dir, &extract_command("bad.tar.gz", "there", ArchiveKind::TarGz, false));
    assert_ne!(code, 0, "{out}");
    assert_eq!(fs::read(dir.join("there").join("keep")).unwrap(), b"keep");
    // A failing run removes the folder it made.
    let (code, out) = run(&dir, &extract_command("bad.tar.gz", "made", ArchiveKind::TarGz, false));
    assert_ne!(code, 0, "{out}");
    assert!(!dir.join("made").exists());
}

#[test]
fn a_folder_that_will_not_be_entered_ends_the_command_without_a_tool() {
    let dir = temp("cd");
    if !available(&dir) {
        return;
    }
    let (code, _) = run(&dir, &compress_command("./nowhere", &names(&["f"]), "o.tar.gz", "p.nexus-part", ArchiveFormat::TarGz, false, None));
    assert_eq!(code, 1);
    assert!(parts(&dir).is_empty() && !dir.join("o.tar.gz").exists());
}
