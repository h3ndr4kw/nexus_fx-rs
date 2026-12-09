//! The `.nxsh` session file (one session per file); see `docs/nxsh-format.md`
//! in the Dart repository.

mod format;
mod store;

pub use format::{
    decode_nxsh, encode_nxsh, file_name_problem, safe_file_name, session_signature, DecodedSession,
    NXSH_EXTENSION, NXSH_FOLDER_FILE,
};
pub(crate) use store::reason;
pub use store::{NxshLoad, NxshSaveReport, NxshStore};
