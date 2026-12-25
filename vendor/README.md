# vendor

## gpui-pre-windows 0.3.10, patched

A copy of the crates.io package `gpui-pre-windows` 0.3.10 with three additions.
The first is a zoom factor on top of the display's scale, which is how the Dart app's
`UiZoom` works (the window is laid out in `size / zoom` and drawn back up).
gpui has no public way to do this: its scale comes from the platform window.
The workspace uses the copy through `[patch.crates-io]` in the root
`Cargo.toml`.

The second is writing files to the clipboard: `write_to_clipboard` ignored an
`ExternalPaths` entry; it now puts a `CF_HDROP` list on the clipboard
(`write_files` in `src/clipboard.rs`, search for `NexusFX patch`), which
Windows Explorer and other apps paste as files. Reading files and images
was already there. Files that are cut have an empty string entry with the
metadata `FILES_CUT` beside them: it is written as `Preferred DropEffect` =
move, and read back from it, also when Windows Explorer did the cutting. The
test of it needs a clipboard, so it moves its process to a window station of
its own and is run alone:
`cargo test -p gpui-pre-windows --lib -- --ignored nexusfx_tests`.

The third is the progress bar on the taskbar button (`src/taskbar_progress.rs`,
`set_taskbar_progress(hwnd, Option<progress>)`, through `ITaskbarList3`), which
the transfer bar of the File Explorer fills in.

The zoom patch (search for `NexusFX patch` and `ui_zoom`):

| File | Change |
|---|---|
| `src/ui_zoom.rs` | New. `set_ui_zoom`, `ui_zoom`, and the message that tells the windows. |
| `src/gpui_windows.rs` | Declares and exports the module. |
| `src/window.rs` | The scale of a new window is multiplied by the zoom. |
| `src/events.rs` | The same on a DPI change; `handle_ui_zoom_changed` lays the window out anew; the smallest window size (`handle_get_min_max_info_msg`) and the monitor test of `handle_move_msg` are taken out of the zoom. |

**A trap for later:** the bounds a window reports (`window_bounds()`,
`bounds()`) are in zoomed units, while the bounds a new window is given are
not. The app does not save window bounds today; one that does must multiply
what it reads by the zoom before it stores it.

**When gpui is upgraded:** replace this folder with the new version of the
package (from `~/.cargo/registry/src/.../gpui-pre-windows-<version>`, without
`.cargo-ok` and `.cargo_vcs_info.json`), apply the changes again, and set
the version in `crates/nexus-app/Cargo.toml`. Then run the app at
`ui_zoom: 1.5` and look at it.
