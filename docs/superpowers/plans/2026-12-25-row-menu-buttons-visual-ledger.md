# Visual ledger: the buttons and the Windows items of the row menu

What was seen on 2026-12-25, on Windows 11 at 125 % scale, in a debug build of the app with an empty home
folder and made-up files. Design: `../specs/2026-12-25-nexus-fx-rs-menu-baris-ikon-design.md`.

## 1. Looked at

| Theme | What |
|---|---|
| Herdr | the menu of a folder; the buttons reached with the arrow keys; two marked rows, Rename off with its reason in the tooltip |
| Light | the menu of a file; the tooltips of Copy and Rename |
| One Dark Pro | the menu of two marked rows |

Opened from the menu, and closed again: the property sheet of a folder, the one sheet of two files,
Windows Explorer with a folder picked, and Windows Explorer with two files picked.

**Not looked at in the app:** Cut and Paste between the app and Windows Explorer, because that would
have written over the clipboard in use. What is put on and read from the clipboard of Windows is tested on
a clipboard of its own (`vendor/README.md`), and the moving on real folders. Moving rows cut on a real
server was not tried: the test sees the job that is put in the queue. `Alt+Enter` was pressed in tests only.

## 2. Differences from Dart

- Cut, Copy, Rename and Delete are buttons at the top of a row's menu. Dart has Copy to Clipboard, Rename
  and Delete as rows, and no Cut.
- Show in Windows File Explorer and Properties, and the keys `Ctrl+X` and `Alt+Enter`, are not in Dart.
- `Ctrl+V` moves files that were cut in Windows Explorer. Dart copies them.
- The menus of the other pages, and the menu below the rows, are as they were.
- Free up space, on files and folders of OneDrive, is not in Dart.

## 3. Free up space

Looked at in Herdr, in a cloud folder made for the picture and registered with Windows only while it was
taken: the menu of the cloud's own folder, of a file that is here (the item is on), and of a file that is in
the cloud only (the item is grey). A click marked the one file and no other, and the status bar said so.

On a real OneDrive folder the marks were only read: the folder itself, 85 folders and 179 files in it were
known for what they are. **Not tried:** freeing a real file there, so how soon OneDrive acts was not seen.
