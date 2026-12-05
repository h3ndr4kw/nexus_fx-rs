# NexusFX (Rust)

A Rust + [gpui](https://crates.io/crates/gpui-pre) port of the NexusFX desktop
app (SSH and local terminal workspace, session manager, notebook, SFTP file
explorer). The Flutter/Dart app at `../nexus_fx` is the reference for how it
looks and behaves.

The work happens in stages; see `docs/superpowers/specs/` and
`docs/superpowers/plans/`. Stage 1A built the UI-free `nexus-core`, and Stage 1B
delivers the `nexus-app` desktop shell (window chrome, sidebar, command palette,
Sessions & Properties dialogs, host-key prompt, Nexus tabs/split panes, and
the Ghostty-backed terminal view).

## Layout

| Crate | What it is |
|---|---|
| `crates/nexus-core` | Everything without a UI: settings and sessions in the Dart file formats, credential vault, known hosts, the ghostty-vt terminal engine, local shell (ConPTY) and SSH connections (jump host, fallback hosts), session logs, and the `Workspace` action surface. Never depends on gpui. |
| `crates/nexus-app` | The gpui desktop app. |

## Requirements

- Windows 10/11 x64. Other platforms are not supported.
- Rust 1.96 or newer with the `x86_64-pc-windows-msvc` toolchain.
- Network access on the first build: `ghostty-vt-sys` downloads the pinned
  prebuilt libghostty-vt release and checks its sha256.
- No Zig or extra linker install is needed: `.cargo/config.toml` links with
  `rust-lld` (shipped with Rust), which the prebuilt library requires.

## Data

The app keeps its data in `%USERPROFILE%\.nexus_fx-rs` (`sessions.json`,
`known_hosts.json`, `snippets.json`, `config\settings.yaml`), in the same
formats as the Dart app. On the first run it copies those files from the Dart
app's `%USERPROFILE%\.nexus_fx`; the Dart folder is only ever read. Session
logs go to `Documents\NexusFX\logs`, as in the Dart app.

## Commands

Run the headless example (opens the local shell through `nexus-core` only,
runs a command and prints the screen):

```powershell
cargo run -p nexus-core --example headless_local
```

Build and run the app:

```powershell
cargo build --release -p nexus-app
target\release\nexus-app.exe            # the desktop app
target\release\nexus-app.exe --smoke    # opens the LOCAL tab, types a command, prints "smoke ok", exits 0
```

Tests:

```powershell
cargo test --workspace
```
