//! The Windows side of the transfer notifications: a toast through WinRT, in
//! the name of a Start-menu shortcut that carries the app's id. Windows shows
//! the toasts of a program that is not installed only when such a shortcut
//! exists; Dart's `local_notifier` makes one the same way, on the first toast.

// A test builds no real toaster (it must never make a shortcut or show a toast).
#![cfg_attr(test, allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, IPersistFile, STGM_READ,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, SetCurrentProcessExplicitAppUserModelID, ShellLink};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, Result};

use crate::shell::notify::Toaster;

/// The app's id for Windows. Not `NexusFX`, so that it never takes the place
/// of the Dart app's.
pub const AUMID: &str = "NexusFX.Rs";
/// The shortcut that gives the id a name and an icon.
pub const SHORTCUT: &str = "NexusFX-rs.lnk";
/// How many shown toasts are kept, so that a click on a recent one still
/// reaches the app.
const HELD: usize = 16;

const SKELETON: &str = r#"<toast activationType="foreground"><visual><binding template="ToastGeneric"><text></text><text></text></binding></visual></toast>"#;

/// `PKEY_AppUserModel_ID`.
const APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

/// A string as a property value (`InitPropVariantFromString` is not in the API,
/// as it is an inline function of the C header).
fn string_variant(text: &str) -> PROPVARIANT {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut value = PROPVARIANT::default();
    unsafe {
        let memory = CoTaskMemAlloc(units.len() * 2) as *mut u16;
        std::ptr::copy_nonoverlapping(units.as_ptr(), memory, units.len());
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        inner.Anonymous.pwszVal = PWSTR(memory);
    }
    value
}

/// The toast as XML. The texts go in as text nodes, never as markup: a file
/// named `<b>&` shows as it is named.
pub fn toast_document(title: &str, body: &str) -> Result<XmlDocument> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(SKELETON))?;
    let texts = doc.GetElementsByTagName(&HSTRING::from("text"))?;
    for (at, text) in [title, body].into_iter().enumerate() {
        let node = texts.Item(at as u32)?;
        node.AppendChild(&doc.CreateTextNode(&HSTRING::from(text))?)?;
    }
    Ok(doc)
}

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn init_com() {
    // Already so on the window's thread; a test thread is not.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

/// Where the shortcut of `dir` points, if it is there.
pub fn shortcut_target(path: &Path) -> Option<PathBuf> {
    init_com();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(wide(path).as_ptr()), STGM_READ).ok()?;
        let mut buffer = [0u16; 1024];
        let mut find = WIN32_FIND_DATAW::default();
        link.GetPath(&mut buffer, &mut find, 0).ok()?;
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
    }
}

/// Makes `NexusFX-rs.lnk` in `dir` for `exe`, with the app's id; one that is
/// there and points at `exe` is left alone, one that points elsewhere is
/// made again. Returns the path of the shortcut.
pub fn ensure_shortcut(dir: &Path, exe: &Path) -> Result<PathBuf> {
    init_com();
    let path = dir.join(SHORTCUT);
    if shortcut_target(&path).is_some_and(|target| target.as_os_str().eq_ignore_ascii_case(exe.as_os_str())) {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).map_err(|e| windows::core::Error::new(windows::core::HRESULT(0x8007_0003u32 as i32), e.to_string()))?;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(wide(exe).as_ptr()))?;
        link.SetIconLocation(PCWSTR(wide(exe).as_ptr()), 0)?;
        let store: IPropertyStore = link.cast()?;
        let mut id = string_variant(AUMID);
        let set = store.SetValue(&APP_USER_MODEL_ID, &id);
        // The store copied it.
        let _ = PropVariantClear(&mut id);
        set?;
        store.Commit()?;
        let file: IPersistFile = link.cast()?;
        file.Save(PCWSTR(wide(&path).as_ptr()), true)?;
    }
    Ok(path)
}

/// `%APPDATA%\Microsoft\Windows\Start Menu\Programs`.
fn programs_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"))
}

pub struct WindowsToaster {
    /// Where the shortcut goes: the real folder in the app, a temp one in a test.
    programs: Option<PathBuf>,
    prepared: OnceLock<()>,
    held: Mutex<Vec<ToastNotification>>,
}

impl WindowsToaster {
    pub fn new() -> WindowsToaster {
        WindowsToaster { programs: programs_dir(), prepared: OnceLock::new(), held: Mutex::new(Vec::new()) }
    }

    /// The shortcut and the process id, once, at the first toast.
    fn prepare(&self) {
        self.prepared.get_or_init(|| {
            let (Some(programs), Ok(exe)) = (&self.programs, std::env::current_exe()) else {
                eprintln!("Transfer notification: no folder for the shortcut");
                return;
            };
            if let Err(e) = ensure_shortcut(programs, &exe) {
                eprintln!("Transfer notification: the shortcut could not be made: {e}");
            }
            if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID)) } {
                eprintln!("Transfer notification: the app id could not be set: {e}");
            }
        });
    }

    fn toast(&self, title: &str, body: &str, on_click: Arc<dyn Fn() + Send + Sync>) -> Result<()> {
        let toast = ToastNotification::CreateToastNotification(&toast_document(title, body)?)?;
        toast.Activated(&TypedEventHandler::new(move |_, _| {
            on_click();
            Ok(())
        }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)?;
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.push(toast);
        if held.len() > HELD {
            held.remove(0);
        }
        Ok(())
    }
}

impl Default for WindowsToaster {
    fn default() -> Self {
        WindowsToaster::new()
    }
}

impl Toaster for WindowsToaster {
    fn show(&self, title: &str, body: &str, on_click: Arc<dyn Fn() + Send + Sync>) {
        self.prepare();
        if let Err(e) = self.toast(title, body, on_click) {
            // Dart: `debugPrint`. A notification that fails is no reason to bother the user.
            eprintln!("Transfer notification failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_stay_text_whatever_they_hold() {
        init_com();
        let doc = toast_document("a <b>bold</b> & \"quoted\"", "line one\nline two <script>").unwrap();
        let xml = doc.GetXml().unwrap().to_string();
        assert!(xml.contains("a &lt;b&gt;bold&lt;/b&gt; &amp; \"quoted\"") || xml.contains("a &lt;b&gt;bold&lt;/b&gt; &amp; &quot;quoted&quot;"), "{xml}");
        assert!(xml.contains("&lt;script&gt;"), "{xml}");
        assert!(!xml.contains("<b>") && !xml.contains("<script>"), "{xml}");
        // Still two texts, in order.
        let texts = doc.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        assert_eq!(texts.Length().unwrap(), 2);
        assert_eq!(texts.Item(0).unwrap().InnerText().unwrap().to_string(), "a <b>bold</b> & \"quoted\"");
    }

    #[test]
    fn empty_texts_make_a_document_too() {
        init_com();
        assert!(toast_document("", "").unwrap().GetXml().unwrap().to_string().contains("<text"));
    }

    #[test]
    fn the_shortcut_is_made_in_the_folder_it_is_given_and_only_once() {
        let dir = tempfile::tempdir().unwrap();
        let programs = dir.path().join("Programs");
        let exe = std::env::current_exe().unwrap();
        let path = ensure_shortcut(&programs, &exe).unwrap();
        assert_eq!(path, programs.join(SHORTCUT));
        assert_eq!(shortcut_target(&path).unwrap().as_os_str().to_ascii_lowercase(), exe.as_os_str().to_ascii_lowercase());
        // It carries the id, which Windows needs to show a toast in its name.
        let bytes = std::fs::read(&path).unwrap();
        let id: Vec<u8> = AUMID.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(bytes.windows(id.len()).any(|w| w == id.as_slice()), "the id is not in the shortcut");
        // Made again, it is left as it is.
        let stamp = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        ensure_shortcut(&programs, &exe).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), stamp);
    }

    #[test]
    fn a_shortcut_that_points_elsewhere_is_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let other = dir.path().join("other.exe");
        std::fs::write(&other, b"x").unwrap();
        let path = ensure_shortcut(dir.path(), &other).unwrap();
        assert_eq!(shortcut_target(&path).unwrap().file_name(), other.file_name());
        ensure_shortcut(dir.path(), &exe).unwrap();
        assert_eq!(shortcut_target(&path).unwrap().file_name(), exe.file_name());
    }
}
