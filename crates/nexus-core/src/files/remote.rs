//! A remote node of the File Explorer: what a pane points at, and the
//! connection its folders are read over (`ExplorerNodeTarget`,
//! `RemoteSession` and the remote half of `FileExplorerService`).
//!
//! The connection is made as a tab's is: the same hosts, jump host, host
//! keys and logins. Then the shell is probed. A shell that runs commands
//! gets SFTP; tmsh (an F5) does not have it and is read through
//! `run util bash`.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use russh_sftp::client::SftpSession;
use tokio::sync::{OnceCell, watch};

use crate::connection::algorithms::build_algorithms;
use crate::connection::ssh::{ExecOutput, SshAuth, SshClient, SshEndpoint, SshSpec, connect_client};
use crate::files::entry::{FileEntry, SortKey, sort_entries};
use crate::files::local::{FilesError, normalize_remote_dir, remote_child, remote_parent};
use crate::files::shell;
use crate::known_hosts::HostKeyVerifier;

/// The folder a remote pane opens in. As it is in Dart: not the user's.
pub const REMOTE_START_DIR: &str = "/home";

/// How long the shell probe of a new connection may take. A probe that
/// does not answer is no tmsh.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long SFTP may take to start.
pub const SFTP_INIT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a server may take to answer the login, and a jump host to
/// open its tunnel. The key question is not counted.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(15);
/// How long tmsh may take to say whether bash is allowed.
pub const BASH_CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// How long one folder may take. (Dart waits for ever.)
pub const LIST_TIMEOUT: Duration = Duration::from_secs(30);

/// What a pane points at.
#[derive(Clone, Debug)]
pub enum NodeTarget {
    Local,
    Ssh {
        /// The name in the pane's header.
        label: String,
        /// The saved session this is, when it is one.
        session_id: Option<String>,
        spec: Box<SshSpec>,
    },
}

/// Which source the other pane uses when it is sent to `source`'s folder
/// (Dart `mirrorTarget`). Two nodes keep their own, to compare the same path
/// on both; a local path means nothing on a node, so then it takes the
/// source too.
pub fn mirror_target(source: &NodeTarget, destination: &NodeTarget) -> NodeTarget {
    if source.is_local() == destination.is_local() { destination.clone() } else { source.clone() }
}

impl NodeTarget {
    /// A saved session: `spec` is its resolved route.
    pub fn session(label: &str, session_id: &str, spec: SshSpec) -> NodeTarget {
        NodeTarget::Ssh { label: label.to_string(), session_id: Some(session_id.to_string()), spec: Box::new(spec) }
    }

    /// `Custom SSH...`: a host typed in. Port 22 and user `root` when not
    /// given; a password, no key, no jump host.
    pub fn custom(host: &str, port: Option<u16>, username: &str, password: &str, home: &Path) -> NodeTarget {
        let host = host.trim();
        let username = username.trim();
        NodeTarget::Ssh {
            label: format!("SSH ({host})"),
            session_id: None,
            spec: Box::new(SshSpec {
                target: SshEndpoint {
                    host: host.to_string(),
                    port: port.unwrap_or(22),
                    fallback_host: None,
                    username: if username.is_empty() { "root".to_string() } else { username.to_string() },
                    auth: SshAuth::Password(password.to_string()),
                },
                jump: None,
                algorithms: build_algorithms("", ""),
                home: home.to_path_buf(),
            }),
        }
    }

    /// `Edit Credentials`: the same node as another user. A key and a
    /// jump host stay; the name and the password are replaced.
    pub fn with_credentials(&self, username: &str, password: &str) -> NodeTarget {
        match self {
            NodeTarget::Local => NodeTarget::Local,
            NodeTarget::Ssh { label, session_id, spec } => {
                let mut spec = spec.clone();
                let username = username.trim();
                spec.target.username = if username.is_empty() { "root".to_string() } else { username.to_string() };
                spec.target.auth = match &spec.target.auth {
                    SshAuth::Password(_) => SshAuth::Password(password.to_string()),
                    SshAuth::Key { path, passphrase, .. } => {
                        SshAuth::Key { path: path.clone(), passphrase: passphrase.clone(), password: password.to_string() }
                    }
                };
                NodeTarget::Ssh { label: label.clone(), session_id: session_id.clone(), spec }
            }
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, NodeTarget::Local)
    }

    /// The name in the pane's header.
    pub fn label(&self) -> &str {
        match self {
            NodeTarget::Local => "Local",
            NodeTarget::Ssh { label, .. } => label,
        }
    }

    pub fn session_id(&self) -> Option<&str> {
        match self {
            NodeTarget::Local => None,
            NodeTarget::Ssh { session_id, .. } => session_id.as_deref(),
        }
    }

    /// Whether the node is reached through a jump host.
    pub fn has_jump(&self) -> bool {
        matches!(self, NodeTarget::Ssh { spec, .. } if spec.jump.is_some())
    }

    /// The host, user and port of a remote node.
    pub fn endpoint(&self) -> Option<&SshEndpoint> {
        match self {
            NodeTarget::Local => None,
            NodeTarget::Ssh { spec, .. } => Some(&spec.target),
        }
    }

    /// Where a pane on this node begins. `local_start` is this
    /// computer's.
    pub fn start_dir(&self, local_start: &str) -> String {
        if self.is_local() { local_start.to_string() } else { REMOTE_START_DIR.to_string() }
    }

    /// What one connection is kept for: `host|port|username|session`.
    /// No password in it.
    pub fn link_key(&self) -> Option<String> {
        match self {
            NodeTarget::Local => None,
            NodeTarget::Ssh { session_id, spec, .. } => Some(format!(
                "{}|{}|{}|{}",
                spec.target.host,
                spec.target.port,
                spec.target.username,
                session_id.as_deref().unwrap_or("")
            )),
        }
    }

    /// `isSameTarget`: both this computer, or the same host, port, user
    /// and session.
    pub fn same_target(&self, other: &NodeTarget) -> bool {
        match (self.link_key(), other.link_key()) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }
}

/// How the folders of one connection are read.
enum Road {
    /// SFTP, with the shell behind it for a folder SFTP will not give.
    Sftp(SftpSession),
    /// `ls -la` on a shell that runs commands.
    Shell,
    /// `ls -la` through tmsh's `run util bash`.
    Tmsh,
}

/// One authenticated connection to a remote node, for browsing.
pub struct RemoteLink {
    client: SshClient,
    road: Road,
    /// Whether commands can be run: not on an account kept to SFTP.
    shell: bool,
    /// Whether tmsh lets this user run bash, kept once tmsh has said. A
    /// question that got no answer is asked again by the next command.
    bash: OnceCell<Result<(), String>>,
    /// Whether what is sent to a command through tmsh reaches bash.
    stdin: OnceCell<bool>,
}

impl RemoteLink {
    /// Connects, probes the shell, and starts SFTP where there can be
    /// one. Dropping the future abandons the attempt and withdraws a
    /// host-key question.
    pub async fn connect(spec: &SshSpec, verifier: Arc<HostKeyVerifier>) -> Result<RemoteLink, FilesError> {
        Self::connect_within(spec, verifier, LOGIN_TIMEOUT).await
    }

    /// As [`RemoteLink::connect`], with `login` in place of `LOGIN_TIMEOUT`.
    pub async fn connect_within(spec: &SshSpec, verifier: Arc<HostKeyVerifier>, login: Duration) -> Result<RemoteLink, FilesError> {
        // The sender lives as long as this future: dropped with it, it
        // cancels the question.
        let (_cancel, cancelled) = watch::channel(false);
        let client = connect_client(spec, verifier, cancelled, Some(login)).await.map_err(FilesError)?;
        let (tmsh, echoed) = match tokio::time::timeout(PROBE_TIMEOUT, client.exec(&shell::probe_command())).await {
            Ok(Ok(out)) => (
                shell::looks_like_tmsh(&format!("{}{}", out.stdout, out.stderr)),
                out.stdout.contains(shell::SHELL_MARKER),
            ),
            _ => (false, false),
        };
        let road = if tmsh {
            Road::Tmsh
        } else {
            let sftp = async {
                let stream = client.subsystem("sftp").await.ok()?;
                let session = SftpSession::new(stream).await.ok()?;
                session.set_timeout(LIST_TIMEOUT.as_secs());
                Some(session)
            };
            match tokio::time::timeout(SFTP_INIT_TIMEOUT, sftp).await {
                Ok(Some(session)) => Road::Sftp(session),
                _ => Road::Shell,
            }
        };
        // Without SFTP the shell is the only road, whatever the probe said.
        let shell = echoed || !matches!(road, Road::Sftp(_));
        Ok(RemoteLink { client, road, shell, bash: OnceCell::new(), stdin: OnceCell::new() })
    }

    /// Whether the login shell is tmsh (an F5).
    pub fn is_tmsh(&self) -> bool {
        matches!(self.road, Road::Tmsh)
    }

    pub fn has_sftp(&self) -> bool {
        matches!(self.road, Road::Sftp(_))
    }

    /// Whether the connection has gone: a new one is to be made.
    pub fn is_closed(&self) -> bool {
        self.client.is_closed()
    }

    /// The host that answered.
    pub fn host(&self) -> &str {
        &self.client.host
    }

    /// Runs a bash command on the node, through tmsh when that is the
    /// shell. No limit of time: that is the caller's.
    pub async fn run(&self, command: &str) -> Result<ExecOutput, FilesError> {
        if !self.is_tmsh() {
            return self.client.exec(command).await.map_err(FilesError);
        }
        self.bash_allowed().await?;
        let out = self.client.exec(&shell::tmsh_wrap(command)).await.map_err(FilesError)?;
        if shell::tmsh_refused(&out.stdout) {
            return Err(FilesError(shell::tmsh_rejected(&out.stdout)));
        }
        Ok(out)
    }

    /// Whether tmsh lets this user run bash; its refusal is the error.
    async fn bash_allowed(&self) -> Result<(), FilesError> {
        let allowed = self
            .bash
            .get_or_try_init(|| async {
                let command = shell::tmsh_probe_command();
                let probe = self.client.exec(&command);
                match tokio::time::timeout(BASH_CHECK_TIMEOUT, probe).await {
                    Ok(Ok(out)) if out.stdout.contains(shell::SHELL_MARKER) => Ok(Ok(())),
                    Ok(Ok(out)) => Ok(Err(shell::bash_denied(&format!("{}{}", out.stdout, out.stderr)))),
                    Ok(Err(message)) => Err(FilesError(message)),
                    Err(_) => Err(FilesError(format!(
                        "{} did not say whether bash is allowed within {} s",
                        self.client.host,
                        BASH_CHECK_TIMEOUT.as_secs()
                    ))),
                }
            })
            .await?;
        allowed.clone().map_err(FilesError)
    }

    /// What the folder `dir` holds: folders first and then by name, with
    /// `..` in front below the root. Gives up after `LIST_TIMEOUT`.
    pub async fn list(&self, dir: &str) -> Result<Vec<FileEntry>, FilesError> {
        self.list_within(dir, LIST_TIMEOUT).await
    }

    pub async fn list_within(&self, dir: &str, limit: Duration) -> Result<Vec<FileEntry>, FilesError> {
        let dir = normalize_remote_dir(dir);
        match tokio::time::timeout(limit, self.read(&dir)).await {
            Ok(result) => result.map(|entries| arranged(entries, &dir)),
            Err(_) => Err(FilesError(format!("{} did not list {dir} within {} s", self.host(), limit.as_secs()))),
        }
    }

    async fn read(&self, dir: &str) -> Result<Vec<FileEntry>, FilesError> {
        // Whatever SFTP refuses the shell is asked for, as in Dart (a
        // server whose SFTP is fenced in). When the shell fails too, it
        // is SFTP's reason that is shown.
        let refused = match &self.road {
            Road::Sftp(sftp) => match sftp.read_dir(dir).await {
                Ok(read) => {
                    return Ok(read
                        .map(|item| {
                            let meta = item.metadata();
                            let is_dir = item.file_type().is_dir();
                            let name = item.file_name();
                            FileEntry {
                                path: remote_child(dir, &name),
                                name,
                                is_dir,
                                size: if is_dir { 0 } else { meta.size.unwrap_or(0) },
                                modified: meta.mtime.map(i64::from),
                                modified_text: None,
                            }
                        })
                        .collect());
                }
                Err(e) => Some(format!("Cannot open {dir}: {e}")),
            },
            Road::Shell | Road::Tmsh => None,
        };
        let out = match self.run(&shell::ls_command(dir)).await {
            Ok(out) => out,
            Err(e) => return Err(refused.map(FilesError).unwrap_or(e)),
        };
        // Dart reads the error text of `ls` as lines of files.
        if out.status.is_some_and(|status| status != 0) {
            let line = out.stderr.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            return Err(FilesError(refused.unwrap_or_else(|| {
                if line.is_empty() {
                    format!("Cannot list {dir}: ls ended with status {}", out.status.unwrap_or(0))
                } else {
                    line.to_string()
                }
            })));
        }
        Ok(shell::parse_ls(&out.stdout, dir))
    }

    /// Says goodbye to the server.
    pub async fn close(self) {
        if let Road::Sftp(sftp) = &self.road {
            let _ = sftp.close().await;
        }
        self.client.close().await;
    }
}

#[path = "remote_ops.rs"]
mod ops;
#[path = "remote_io.rs"]
mod io;
#[path = "remote_text.rs"]
mod text;
#[path = "remote_archive.rs"]
mod archive;
pub use io::{Child, Flow, IDLE, Seen};
pub(crate) use io::pump;

fn arranged(mut entries: Vec<FileEntry>, dir: &str) -> Vec<FileEntry> {
    sort_entries(&mut entries, SortKey::Name, false);
    if dir != "/" {
        entries.insert(0, FileEntry::parent(remote_parent(dir)));
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn home() -> PathBuf {
        PathBuf::from("home")
    }

    #[test]
    fn a_typed_host_is_root_on_port_22_with_a_password() {
        let node = NodeTarget::custom(" 10.0.0.5 ", None, " ", "pw", &home());
        assert_eq!(node.label(), "SSH (10.0.0.5)");
        let ep = node.endpoint().unwrap();
        assert_eq!((ep.host.as_str(), ep.port, ep.username.as_str()), ("10.0.0.5", 22, "root"));
        assert_eq!(ep.auth, SshAuth::Password("pw".into()));
        assert_eq!(node.session_id(), None);
        let NodeTarget::Ssh { spec, .. } = &node else { panic!() };
        assert!(spec.jump.is_none());
        let node = NodeTarget::custom("h", Some(2222), "me", "", &home());
        let ep = node.endpoint().unwrap();
        assert_eq!((ep.port, ep.username.as_str()), (2222, "me"));
    }

    #[test]
    fn nodes_are_the_same_by_host_port_user_and_session() {
        let a = NodeTarget::custom("h", None, "me", "one", &home());
        assert!(a.same_target(&NodeTarget::custom("h", Some(22), "me", "two", &home())));
        assert!(!a.same_target(&NodeTarget::custom("h", Some(23), "me", "one", &home())));
        assert!(!a.same_target(&NodeTarget::custom("h", None, "you", "one", &home())));
        assert!(!a.same_target(&NodeTarget::custom("g", None, "me", "one", &home())));
        assert!(!a.same_target(&NodeTarget::Local));
        assert!(NodeTarget::Local.same_target(&NodeTarget::Local));
        let NodeTarget::Ssh { spec, .. } = a.clone() else { panic!() };
        let saved = NodeTarget::session("lab", "s1", *spec.clone());
        assert!(!a.same_target(&saved));
        assert!(saved.same_target(&NodeTarget::session("renamed", "s1", *spec)));
        assert_eq!(saved.label(), "lab");
        assert_eq!(saved.link_key().unwrap(), "h|22|me|s1");
        assert_eq!(a.link_key().unwrap(), "h|22|me|");
        assert_eq!(NodeTarget::Local.link_key(), None);
        // The password is in neither the key nor what is printed.
        let secret = NodeTarget::custom("h", None, "me", "hunter2-not-shown", &home());
        assert!(!format!("{secret:?}").contains("hunter2"));
    }

    #[test]
    fn other_credentials_keep_the_key_and_the_jump_host() {
        let mut node = NodeTarget::custom("h", None, "me", "old", &home());
        if let NodeTarget::Ssh { spec, .. } = &mut node {
            spec.target.auth = SshAuth::Key { path: "id".into(), passphrase: Some("pp".into()), password: "old".into() };
            spec.jump = Some(SshEndpoint {
                host: "jump".into(),
                port: 22,
                fallback_host: None,
                username: "j".into(),
                auth: SshAuth::Password("jp".into()),
            });
        }
        let edited = node.with_credentials(" admin ", "new");
        let NodeTarget::Ssh { spec, label, .. } = &edited else { panic!() };
        assert_eq!(label, "SSH (h)");
        assert_eq!(spec.target.username, "admin");
        assert_eq!(spec.target.auth, SshAuth::Key { path: "id".into(), passphrase: Some("pp".into()), password: "new".into() });
        assert_eq!(spec.jump.as_ref().unwrap().host, "jump");
        // Another user is another connection.
        assert!(!edited.same_target(&node));
        let plain = NodeTarget::custom("h", None, "me", "old", &home()).with_credentials("", "new");
        let ep = plain.endpoint().unwrap();
        assert_eq!((ep.username.as_str(), &ep.auth), ("root", &SshAuth::Password("new".into())));
        assert!(NodeTarget::Local.with_credentials("a", "b").is_local());
    }

    #[test]
    fn a_pane_begins_in_home_on_a_server_and_in_the_users_folder_here() {
        assert_eq!(NodeTarget::Local.start_dir(r"C:\Users\me"), r"C:\Users\me");
        assert_eq!(NodeTarget::custom("h", None, "", "", &home()).start_dir(r"C:\Users\me"), "/home");
    }

    #[test]
    fn a_listing_is_folders_first_with_the_parent_below_the_root() {
        let entry = |name: &str, is_dir: bool| FileEntry {
            name: name.into(),
            path: format!("/var/{name}"),
            is_dir,
            size: 0,
            modified: None,
            modified_text: None,
        };
        let listed = arranged(vec![entry("b", false), entry("log", true), entry("A", false)], "/var");
        let names: Vec<_> = listed.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["..", "log", "A", "b"]);
        assert_eq!(listed[0].path, "/");
        assert!(arranged(vec![entry("x", false)], "/").iter().all(|e| !e.is_parent()));
    }
}

#[cfg(test)]
mod mirror_tests {
    use super::*;

    #[test]
    fn two_of_a_kind_keep_their_own_and_a_local_path_never_goes_to_a_node() {
        let home = Path::new("h");
        let (a, b) = (NodeTarget::custom("a", None, "u", "p", home), NodeTarget::custom("b", None, "u", "p", home));
        assert_eq!(mirror_target(&a, &b).label(), "SSH (b)", "two nodes keep their own");
        assert!(mirror_target(&NodeTarget::Local, &NodeTarget::Local).is_local());
        assert_eq!(mirror_target(&a, &NodeTarget::Local).label(), "SSH (a)", "a node's path means nothing here");
        assert!(mirror_target(&NodeTarget::Local, &a).is_local(), "a local path means nothing on a node");
    }
}
