//! The desktop programs files are handed to: the text editors, Wireshark
//! and the application Windows has for a file (`ExternalTools` in the Dart
//! app, `external_tools.dart`).
//!
//! A program is started with its own arguments and never through a shell,
//! so that a name with `&`, `^` or `"` in it is a name and nothing else.
//! Everything that starts or looks for a program goes through [`Launcher`],
//! so that the tests start nothing.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

use crate::files::FileEntry;
use crate::files::cloud::CloudSpace;

/// What a file is opened with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Editor {
    NotepadPlusPlus,
    Nvim,
    VsCode,
    Zed,
    /// The viewer of this app: no program is started.
    Builtin,
}

impl Editor {
    /// In the order of the Open With dialog.
    pub const ALL: [Editor; 5] = [Editor::NotepadPlusPlus, Editor::Nvim, Editor::VsCode, Editor::Zed, Editor::Builtin];

    pub fn label(self) -> &'static str {
        match self {
            Editor::NotepadPlusPlus => "Notepad++",
            Editor::Nvim => "Neovim (nvim)",
            Editor::VsCode => "VS Code",
            Editor::Zed => "Zed",
            Editor::Builtin => "Built-in Viewer",
        }
    }

    /// The file names `where.exe` is asked for.
    #[cfg(windows)]
    fn commands(self) -> &'static [&'static str] {
        match self {
            Editor::NotepadPlusPlus => &["notepad++.exe", "notepad++"],
            Editor::Nvim => &["nvim.exe", "nvim"],
            Editor::VsCode => &["code.cmd", "code.exe", "code"],
            Editor::Zed => &["zed.exe", "zed"],
            Editor::Builtin => &[],
        }
    }
}

/// How `Enter` treats a file, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// What Windows has for it (documents, pictures, archives, programs).
    DefaultApp,
    /// A `.log` or `.txt`: the user chooses an editor.
    Text,
    /// A capture: Wireshark.
    Pcap,
    /// The viewer of this app.
    Other,
}

const DEFAULT_APP: &[&str] = &[
    "doc", "docx", "dot", "dotx", "rtf", "odt", "xls", "xlsx", "xlsm", "xlsb", "xlt", "xltx", "ods", "ppt", "pptx", "pps",
    "ppsx", "odp", "pdf", "vsd", "vsdx", "one", "msg", "eml", "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico",
    "tif", "tiff", "mp3", "wav", "mp4", "mkv", "avi", "mov", "wmv", "zip", "rar", "7z", "tar", "gz", "tgz", "iso", "exe",
    "msi", "html", "htm",
];

/// Types that run when opened, for what comes from a node.
const RUNNABLE: &[&str] = &["exe", "msi", "bat", "cmd", "ps1", "scr", "com", "lnk", "vbs", "jar"];

/// The extension of a name, lower case; none for `readme` and `a.`.
fn extension(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    (dot + 1 < name.len()).then(|| name[dot + 1..].to_lowercase())
}

pub fn kind_of(name: &str) -> Kind {
    let lower = name.to_lowercase();
    if extension(name).is_some_and(|e| DEFAULT_APP.contains(&e.as_str())) {
        Kind::DefaultApp
    } else if lower.ends_with(".log") || lower.ends_with(".txt") {
        Kind::Text
    } else if lower.ends_with(".pcap") || lower.ends_with(".pcapng") || lower.ends_with(".cap") {
        Kind::Pcap
    } else {
        Kind::Other
    }
}

/// Whether opening the file runs it.
pub fn is_runnable(name: &str) -> bool {
    extension(name).is_some_and(|e| RUNNABLE.contains(&e.as_str()))
}

/// The name Merge proposes: `merged_<millis>.<extension of the first
/// file, or txt>`.
pub fn merged_name(first: &str, millis: u128) -> String {
    let ext = if first.contains('.') { first.rsplit('.').next().unwrap_or("txt") } else { "txt" };
    format!("merged_{millis}.{ext}")
}

fn safe_host() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_][A-Za-z0-9._:-]*$").expect("a fixed pattern"))
}

fn safe_user() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_][A-Za-z0-9._-]*[$]?$").expect("a fixed pattern"))
}

/// `Uri.encodeComponent`: what is not unreserved becomes `%XX`.
fn encode_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The arguments that make `editor` open the folder `path` of a host over
/// SSH, or `None` for an editor that cannot, or a host, user or path that
/// is not safe to hand over.
pub fn remote_folder_args(editor: Editor, host: &str, port: u16, user: &str, path: &str) -> Option<Vec<String>> {
    if !safe_host().is_match(host) || (!user.is_empty() && !safe_user().is_match(user)) || !path.starts_with('/') {
        return None;
    }
    let encoded = path.split('/').map(encode_component).collect::<Vec<_>>().join("/");
    let login = if user.is_empty() { String::new() } else { format!("{user}@") };
    match editor {
        Editor::VsCode => {
            // Remote - SSH takes no port from `user@host`: it reads one from
            // a hex-encoded JSON authority.
            let authority = if port == 22 {
                format!("{login}{host}")
            } else {
                let user_part = if user.is_empty() { String::new() } else { format!(",\"user\":\"{user}\"") };
                let json = format!("{{\"hostName\":\"{host}\"{user_part},\"port\":{port}}}");
                json.bytes().map(|b| format!("{b:02x}")).collect()
            };
            Some(vec!["--folder-uri".into(), format!("vscode-remote://ssh-remote+{authority}{encoded}")])
        }
        Editor::Zed => {
            let address = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
            let suffix = if port == 22 { String::new() } else { format!(":{port}") };
            Some(vec![format!("ssh://{login}{address}{suffix}{encoded}")])
        }
        _ => None,
    }
}

/// Looks for and starts programs. [`System`] does it on this computer.
pub trait Launcher: Send + Sync {
    /// Where `editor` is installed.
    fn editor_path(&self, editor: Editor) -> Option<PathBuf>;
    fn wireshark_path(&self) -> Option<PathBuf>;
    /// Starts `editor` on the file; false when it could not be started.
    fn launch_editor(&self, editor: Editor, file: &Path) -> bool;
    /// Starts a graphical editor with these arguments.
    fn launch_args(&self, editor: Editor, args: &[String]) -> bool;
    fn launch_wireshark(&self, file: &Path) -> bool;
    /// Opens the file with the application Windows has for it.
    fn open_default(&self, file: &Path) -> bool;
    /// Opens the folder the files are in with Windows Explorer, the files
    /// picked. They are all in one folder. Only Windows can.
    fn show_in_explorer(&self, _files: &[PathBuf]) -> bool {
        false
    }
    /// The property sheet Windows has for the files, one for all of them.
    /// Call it on the thread of the windows, outside an update: the sheet
    /// needs its message loop. Only Windows can.
    fn show_properties(&self, _files: &[PathBuf]) -> bool {
        false
    }
    /// What can be freed of rows that are all in one folder of this computer.
    fn cloud_space(&self, _entries: &[FileEntry]) -> CloudSpace {
        CloudSpace::NotCloud
    }
    /// Asks the cloud the files are kept in to free their space here. How
    /// many of them could not be asked for.
    fn free_up_space(&self, files: &[PathBuf]) -> usize {
        files.len()
    }

    fn is_installed(&self, editor: Editor) -> bool {
        editor == Editor::Builtin || self.editor_path(editor).is_some()
    }
}

/// The programs of this computer.
pub struct System;

#[cfg(windows)]
mod win {
    use std::ffi::{OsStr, OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use super::{CloudSpace, FileEntry, Editor, Launcher, System};

    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    const DETACHED_PROCESS: u32 = 0x0000_0008;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ILCreateFromPathW(path: *const u16) -> *mut c_void;
        fn ILFindLastID(ids: *const c_void) -> *const c_void;
        fn ILFree(ids: *mut c_void);
        fn SHOpenFolderAndSelectItems(folder: *const c_void, count: u32, items: *const *const c_void, flags: u32) -> i32;
        fn SHObjectProperties(hwnd: isize, kind: u32, name: *const u16, page: *const u16) -> i32;
        fn SHCreateDataObject(
            folder: *const c_void,
            count: u32,
            items: *const *const c_void,
            inner: *const c_void,
            id: *const Guid,
            out: *mut *mut c_void,
        ) -> i32;
        fn SHMultiFileProperties(data: *mut c_void, flags: u32) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *const c_void, model: u32) -> i32;
        fn CoUninitialize();
    }

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    const IID_IDATAOBJECT: Guid = Guid(0x0000_010E, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// The path as the shell reads it: with backslashes only.
    pub(super) fn shell_path(path: &Path) -> PathBuf {
        let units: Vec<u16> = path.as_os_str().encode_wide().map(|u| if u == u16::from(b'/') { u16::from(b'\\') } else { u }).collect();
        OsString::from_wide(&units).into()
    }

    /// The name the shell has for a file: a list of item ids.
    struct Ids(*mut c_void);

    impl Ids {
        fn of(path: &Path) -> Option<Ids> {
            let path = wide(shell_path(path).as_os_str());
            // SAFETY: the string ends in NUL and lives across the call.
            let ids = unsafe { ILCreateFromPathW(path.as_ptr()) };
            (!ids.is_null()).then_some(Ids(ids))
        }

        /// The part that names the file in its folder. It lives as long as `self`.
        fn in_folder(&self) -> *const c_void {
            // SAFETY: a list the shell made.
            unsafe { ILFindLastID(self.0) }
        }
    }

    impl Drop for Ids {
        fn drop(&mut self) {
            // SAFETY: made by `ILCreateFromPathW` and freed once.
            unsafe { ILFree(self.0) }
        }
    }

    /// The folder the files are in, and the files. `None` when one of them
    /// is gone: the shell is not asked then, as it would put up a message.
    fn picked(files: &[PathBuf]) -> Option<(Ids, Vec<Ids>)> {
        let folder = files.first()?.parent()?;
        if files.iter().any(|file| std::fs::symlink_metadata(file).is_err()) {
            return None;
        }
        Some((Ids::of(folder)?, files.iter().map(|file| Ids::of(file)).collect::<Option<_>>()?))
    }

    fn open_folder_of(files: &[PathBuf]) -> bool {
        let Some((folder, files)) = picked(files) else { return false };
        let items: Vec<*const c_void> = files.iter().map(Ids::in_folder).collect();
        // SAFETY: the folder and the items live across the call.
        unsafe { SHOpenFolderAndSelectItems(folder.0, items.len() as u32, items.as_ptr(), 0) >= 0 }
    }

    /// One property sheet for more than one file.
    fn merged_properties(folder: &Ids, files: &[Ids]) -> bool {
        let items: Vec<*const c_void> = files.iter().map(Ids::in_folder).collect();
        let mut data: *mut c_void = std::ptr::null_mut();
        // SAFETY: the folder and the items live across the call, which makes an `IDataObject` in `data`.
        let made = unsafe {
            SHCreateDataObject(folder.0, items.len() as u32, items.as_ptr(), std::ptr::null(), &IID_IDATAOBJECT, &mut data)
        };
        if made < 0 || data.is_null() {
            return false;
        }
        // SAFETY: `data` is the object made above. The sheet takes a reference of its own; ours is given
        // back through the third entry of the table every COM object begins with, `Release`.
        unsafe {
            let shown = SHMultiFileProperties(data, 0) >= 0;
            let table = *data.cast::<*const [unsafe extern "system" fn(*mut c_void) -> u32; 3]>();
            ((*table)[2])(data);
            shown
        }
    }

    fn env(name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    fn first_file(candidates: Vec<PathBuf>) -> Option<PathBuf> {
        candidates.into_iter().find(|p| p.is_file())
    }

    /// `where.exe <name>`: the first line that is a file.
    fn where_is(name: &str) -> Option<PathBuf> {
        let mut command = Command::new("where.exe");
        command.arg(name).stdin(Stdio::null()).stderr(Stdio::null());
        // CREATE_NO_WINDOW: the window app has no console, so a console
        // program run without it would flash a window of its own.
        command.creation_flags(0x0800_0000);
        let out = command.output().ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).find(|p| p.is_file())
    }

    fn program_dirs() -> (String, String, String) {
        (
            env("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into()),
            env("ProgramFiles(x86)").unwrap_or_else(|| r"C:\Program Files (x86)".into()),
            env("LOCALAPPDATA").unwrap_or_default(),
        )
    }

    fn fixed_paths(editor: Editor) -> Vec<PathBuf> {
        let (files, files86, local) = program_dirs();
        let mut paths: Vec<String> = Vec::new();
        let local_dir = |tail: &str| (!local.is_empty()).then(|| format!(r"{local}\{tail}"));
        match editor {
            Editor::NotepadPlusPlus => {
                paths.extend([
                    r"C:\Program Files\Notepad++\notepad++.exe".to_string(),
                    r"C:\Program Files (x86)\Notepad++\notepad++.exe".to_string(),
                    format!(r"{files}\Notepad++\notepad++.exe"),
                    format!(r"{files86}\Notepad++\notepad++.exe"),
                ]);
                paths.extend(local_dir(r"Programs\Notepad++\notepad++.exe"));
            }
            Editor::Nvim => {
                paths.extend([
                    r"C:\Program Files\Neovim\bin\nvim.exe".to_string(),
                    r"C:\Program Files (x86)\Neovim\bin\nvim.exe".to_string(),
                    format!(r"{files}\Neovim\bin\nvim.exe"),
                    r"C:\tools\neovim\bin\nvim.exe".to_string(),
                    r"C:\ProgramData\chocolatey\bin\nvim.exe".to_string(),
                ]);
                paths.extend(local_dir(r"Programs\Neovim\bin\nvim.exe"));
                paths.extend(local_dir(r"Neovim\bin\nvim.exe"));
            }
            Editor::VsCode => {
                paths.extend(local_dir(r"Programs\Microsoft VS Code\Code.exe"));
                paths.extend([
                    r"C:\Program Files\Microsoft VS Code\Code.exe".to_string(),
                    format!(r"{files}\Microsoft VS Code\Code.exe"),
                    format!(r"{files86}\Microsoft VS Code\Code.exe"),
                ]);
            }
            Editor::Zed => {
                paths.extend(local_dir(r"Programs\Zed\bin\Zed.exe"));
                paths.extend(local_dir(r"Programs\Zed\bin\zed.exe"));
                paths.extend(local_dir(r"Programs\Zed\Zed.exe"));
                paths.extend(local_dir(r"Zed\zed.exe"));
                paths.extend([r"C:\Program Files\Zed\zed.exe".to_string(), format!(r"{files}\Zed\zed.exe")]);
            }
            Editor::Builtin => {}
        }
        paths.into_iter().map(PathBuf::from).collect()
    }

    /// Starts `exe` and lets it go; its output is nobody's.
    fn start(mut command: Command) -> bool {
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command.spawn().is_ok()
    }

    impl Launcher for System {
        fn editor_path(&self, editor: Editor) -> Option<PathBuf> {
            if editor == Editor::Builtin {
                return None;
            }
            first_file(fixed_paths(editor)).or_else(|| editor.commands().iter().find_map(|name| where_is(name)))
        }

        fn wireshark_path(&self) -> Option<PathBuf> {
            let (files, files86, local) = program_dirs();
            let mut candidates = vec![
                PathBuf::from(r"C:\Program Files\Wireshark\Wireshark.exe"),
                PathBuf::from(r"C:\Program Files (x86)\Wireshark\Wireshark.exe"),
                PathBuf::from(format!(r"{files}\Wireshark\Wireshark.exe")),
                PathBuf::from(format!(r"{files86}\Wireshark\Wireshark.exe")),
            ];
            if !local.is_empty() {
                candidates.push(PathBuf::from(format!(r"{local}\Programs\Wireshark\Wireshark.exe")));
            }
            first_file(candidates).or_else(|| where_is("wireshark"))
        }

        fn launch_editor(&self, editor: Editor, file: &Path) -> bool {
            let Some(exe) = self.editor_path(editor) else { return false };
            if editor == Editor::Nvim {
                // A program of the console: in Windows Terminal, else in a
                // console of its own. No shell sits between (see `;` below).
                // Windows Terminal splits its own command line at every `;`,
                // even inside quotes, so a name with one gets a console.
                let wt = env("LOCALAPPDATA")
                    .map(|l| PathBuf::from(format!(r"{l}\Microsoft\WindowsApps\wt.exe")))
                    .filter(|p| p.is_file() && !file.to_string_lossy().contains(';'));
                return match wt {
                    Some(wt) => {
                        let mut command = Command::new(wt);
                        command.arg(&exe).arg(file).creation_flags(DETACHED_PROCESS);
                        start(command)
                    }
                    None => {
                        let mut command = Command::new(&exe);
                        command.arg(file).creation_flags(CREATE_NEW_CONSOLE);
                        start(command)
                    }
                };
            }
            // `code.cmd` and the like: std guards the arguments of a script.
            let mut command = Command::new(exe);
            command.arg(file).creation_flags(DETACHED_PROCESS);
            start(command)
        }

        fn launch_args(&self, editor: Editor, args: &[String]) -> bool {
            let Some(exe) = self.editor_path(editor) else { return false };
            let mut command = Command::new(exe);
            command.args(args).creation_flags(DETACHED_PROCESS);
            start(command)
        }

        fn launch_wireshark(&self, file: &Path) -> bool {
            let Some(exe) = self.wireshark_path() else { return false };
            let mut command = Command::new(exe);
            command.arg(file).creation_flags(DETACHED_PROCESS);
            start(command)
        }

        fn open_default(&self, file: &Path) -> bool {
            #[link(name = "shell32")]
            unsafe extern "system" {
                fn ShellExecuteW(hwnd: isize, verb: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
            }
            let verb = wide(OsStr::new("open"));
            let target = wide(file.as_os_str());
            // SAFETY: both strings end in NUL and live across the call; the other
            // arguments are null or plain numbers. The result above 32 means success.
            let result = unsafe { ShellExecuteW(0, verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
            result > 32
        }

        fn show_in_explorer(&self, files: &[PathBuf]) -> bool {
            // On a thread of its own, where COM is started for this alone.
            let work = || {
                const APARTMENT_THREADED: u32 = 2;
                // SAFETY: each start that succeeds is ended on the same thread, after the work.
                let started = unsafe { CoInitializeEx(std::ptr::null(), APARTMENT_THREADED) } >= 0;
                let shown = open_folder_of(files);
                if started {
                    unsafe { CoUninitialize() };
                }
                shown
            };
            std::thread::scope(|scope| scope.spawn(work).join().unwrap_or(false))
        }

        fn show_properties(&self, files: &[PathBuf]) -> bool {
            let Some((folder, ids)) = picked(files) else { return false };
            if let [file] = files {
                const FILE_PATH: u32 = 2;
                let name = wide(shell_path(file).as_os_str());
                // SAFETY: the string ends in NUL and lives across the call; no window owns the sheet.
                return unsafe { SHObjectProperties(0, FILE_PATH, name.as_ptr(), std::ptr::null()) != 0 };
            }
            merged_properties(&folder, &ids)
        }

        fn cloud_space(&self, entries: &[FileEntry]) -> CloudSpace {
            crate::files::cloud::cloud_space(entries)
        }

        fn free_up_space(&self, files: &[PathBuf]) -> usize {
            crate::files::cloud::free_up_space(files)
        }
    }
}

#[cfg(not(windows))]
impl Launcher for System {
    fn editor_path(&self, _: Editor) -> Option<PathBuf> {
        None
    }
    fn wireshark_path(&self) -> Option<PathBuf> {
        None
    }
    fn launch_editor(&self, _: Editor, _: &Path) -> bool {
        false
    }
    fn launch_args(&self, _: Editor, _: &[String]) -> bool {
        false
    }
    fn launch_wireshark(&self, _: &Path) -> bool {
        false
    }
    fn open_default(&self, _: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_how_it_is_opened() {
        assert_eq!(kind_of("a.DOCX"), Kind::DefaultApp);
        assert_eq!(kind_of("setup.exe"), Kind::DefaultApp);
        assert_eq!(kind_of("page.HTM"), Kind::DefaultApp);
        assert_eq!(kind_of("x.log"), Kind::Text);
        assert_eq!(kind_of("X.TXT"), Kind::Text);
        assert_eq!(kind_of("c.pcapng"), Kind::Pcap);
        assert_eq!(kind_of("c.CAP"), Kind::Pcap);
        assert_eq!(kind_of("readme"), Kind::Other);
        assert_eq!(kind_of("a."), Kind::Other);
        assert_eq!(kind_of("nginx.conf"), Kind::Other);
        assert_eq!(kind_of(".gitignore"), Kind::Other);
    }

    #[test]
    fn what_runs_when_opened_is_known() {
        for name in ["a.exe", "a.MSI", "a.bat", "a.cmd", "a.ps1", "a.scr", "a.com", "a.lnk", "a.vbs", "a.jar"] {
            assert!(is_runnable(name), "{name}");
        }
        assert!(!is_runnable("a.txt") && !is_runnable("exe") && !is_runnable("a.docx"));
        // `bat` and the like are not Dart's default-app types: the viewer takes them.
        assert_eq!(kind_of("a.bat"), Kind::Other);
    }

    #[test]
    fn merge_proposes_the_extension_of_the_first_file() {
        assert_eq!(merged_name("a.log", 5), "merged_5.log");
        assert_eq!(merged_name("noext", 5), "merged_5.txt");
        assert_eq!(merged_name("a.tar.gz", 7), "merged_7.gz");
    }

    #[test]
    fn a_folder_of_a_node_opens_over_ssh() {
        let code = remote_folder_args(Editor::VsCode, "10.0.0.5", 22, "root", "/var/log").unwrap();
        assert_eq!(code, vec!["--folder-uri", "vscode-remote://ssh-remote+root@10.0.0.5/var/log"]);
        let code = remote_folder_args(Editor::VsCode, "h", 2222, "u", "/a b/c").unwrap();
        let json = r#"{"hostName":"h","user":"u","port":2222}"#;
        let hex: String = json.bytes().map(|b| format!("{b:02x}")).collect();
        assert_eq!(code[1], format!("vscode-remote://ssh-remote+{hex}/a%20b/c"));
        let nouser = remote_folder_args(Editor::VsCode, "h", 2222, "", "/x").unwrap();
        let json = r#"{"hostName":"h","port":2222}"#;
        let hex: String = json.bytes().map(|b| format!("{b:02x}")).collect();
        assert_eq!(nouser[1], format!("vscode-remote://ssh-remote+{hex}/x"));
        assert_eq!(remote_folder_args(Editor::Zed, "fe80::1", 2200, "me", "/p").unwrap(), vec!["ssh://me@[fe80::1]:2200/p"]);
        assert_eq!(remote_folder_args(Editor::Zed, "h", 22, "", "/p").unwrap(), vec!["ssh://h/p"]);
    }

    #[test]
    fn a_host_user_or_path_that_is_not_safe_is_not_handed_over() {
        assert!(remote_folder_args(Editor::VsCode, "-oProxyCommand=x", 22, "u", "/p").is_none());
        assert!(remote_folder_args(Editor::VsCode, "h", 22, "a b", "/p").is_none());
        assert!(remote_folder_args(Editor::Zed, "h", 22, "u", "rel").is_none());
        assert!(remote_folder_args(Editor::Zed, "h;ls", 22, "u", "/p").is_none());
        assert!(remote_folder_args(Editor::NotepadPlusPlus, "h", 22, "u", "/p").is_none());
        assert!(remote_folder_args(Editor::Builtin, "h", 22, "u", "/p").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn the_shell_gets_backslashes() {
        // A typed path may have the others, which the shell does not read.
        // Two paths are equal with either, so the texts are compared.
        let shell = |path: &str| win::shell_path(Path::new(path)).to_string_lossy().into_owned();
        assert_eq!(shell("C:/Dev/a b.txt"), r"C:\Dev\a b.txt");
        assert_eq!(shell(r"\\host\share\x"), r"\\host\share\x");
    }

    // The files are looked for first: the shell would put up a message of its own.
    #[cfg(windows)]
    #[test]
    fn a_file_that_is_gone_is_not_shown() {
        let home = tempfile::tempdir().unwrap();
        let gone = [home.path().join("gone.txt"), home.path().join("gone too.txt")];
        for files in [&gone[..0], &gone[..1], &gone[..]] {
            assert!(!System.show_in_explorer(files));
            assert!(!System.show_properties(files));
        }
    }

    #[test]
    fn the_viewer_needs_no_program() {
        struct None_;
        impl Launcher for None_ {
            fn editor_path(&self, _: Editor) -> Option<PathBuf> {
                None
            }
            fn wireshark_path(&self) -> Option<PathBuf> {
                None
            }
            fn launch_editor(&self, _: Editor, _: &Path) -> bool {
                false
            }
            fn launch_args(&self, _: Editor, _: &[String]) -> bool {
                false
            }
            fn launch_wireshark(&self, _: &Path) -> bool {
                false
            }
            fn open_default(&self, _: &Path) -> bool {
                false
            }
        }
        assert!(None_.is_installed(Editor::Builtin));
        assert!(!None_.is_installed(Editor::Zed));
        assert_eq!(Editor::ALL.len(), 5);
        assert_eq!(Editor::Builtin.label(), "Built-in Viewer");
    }
}
