//! Files for the File Explorer. `entry`, `prefs` and what follows them are
//! the parity port of the Dart app at `eec7d17`; `models` and `service`
//! are an earlier port that the app does not use.

pub mod archive;
pub mod archive_local;
pub mod cloud;
pub mod entry;
pub mod diff;
pub mod external;
pub mod file_type;
pub mod folder_size;
pub(crate) mod links;
pub mod local;
pub mod models;
pub mod ops;
pub mod pane;
pub mod places;
pub mod prefs;
pub mod remote;
pub mod service;
pub mod shell;
pub mod text;
pub mod transfer;

pub use entry::{FileEntry, SortKey, format_modified_in, format_size, format_size_column, sort_entries};
pub use local::{DriveKind, LocalDrive, local_drives};
pub use local::{
    Crumb, FilesError, TYPED_PATH_POSIX, TYPED_PATH_WINDOWS, crumbs, default_local_dir, list_local, local_parent,
    normalize_remote_dir, remote_child, remote_parent, validate_typed_path,
};
pub use ops::validate_new_name;
pub use pane::PaneState;
pub use places::{DriveInfo, DriveSpace, UserFolder, cloud_folders, drive_info, drive_title, user_folders};
pub use remote::{LIST_TIMEOUT, NodeTarget, REMOTE_START_DIR, RemoteLink, mirror_target};
pub use prefs::{Density, ExplorerFont, IconTheme, StatusBarStyle};
