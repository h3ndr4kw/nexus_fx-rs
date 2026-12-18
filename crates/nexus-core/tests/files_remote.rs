//! Remote folders for the File Explorer, against the in-process server:
//! SFTP, the `ls -la` road, and tmsh (an F5).

mod support;

use nexus_core::files::shell::ls_command;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nexus_core::connection::algorithms::build_algorithms;
use nexus_core::connection::ssh::{SshAuth, SshEndpoint, SshSpec};
use nexus_core::files::{FileEntry, RemoteLink};
use nexus_core::known_hosts::{HostKeyDecision, HostKeyPrompt, HostKeyVerifier, KnownHosts, Prompter};
use support::{Exec, FakeFile, FakeFiles, ServerOptions, TestServer};
use tokio::sync::oneshot;

struct Scripted {
    decision: HostKeyDecision,
    prompts: Mutex<Vec<HostKeyPrompt>>,
}

impl Prompter for Scripted {
    fn host_key(&self, prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        self.prompts.lock().unwrap().push(prompt);
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(self.decision);
        rx
    }
}

/// Never answers; says when it was asked and when the question was
/// withdrawn.
#[derive(Default)]
struct Silent {
    waiting: Mutex<Vec<oneshot::Sender<HostKeyDecision>>>,
    cancelled: Mutex<Vec<u64>>,
}

impl Prompter for Silent {
    fn host_key(&self, _prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        let (tx, rx) = oneshot::channel();
        self.waiting.lock().unwrap().push(tx);
        rx
    }
    fn cancel(&self, request: u64) {
        self.cancelled.lock().unwrap().push(request);
    }
}

fn verifier(dir: &Path, prompter: Arc<dyn Prompter>) -> Arc<HostKeyVerifier> {
    let hosts = Arc::new(Mutex::new(KnownHosts::load(dir.join("known_hosts"))));
    Arc::new(HostKeyVerifier::new(hosts, prompter))
}

fn trusting(dir: &Path) -> (Arc<HostKeyVerifier>, Arc<Scripted>) {
    let prompter = Arc::new(Scripted { decision: HostKeyDecision::TrustOnce, prompts: Mutex::new(Vec::new()) });
    (verifier(dir, prompter.clone()), prompter)
}

fn spec(port: u16, password: &str, home: &Path) -> SshSpec {
    SshSpec {
        target: SshEndpoint {
            host: "127.0.0.1".into(),
            port,
            fallback_host: None,
            username: "admin".into(),
            auth: SshAuth::Password(password.into()),
        },
        jump: None,
        algorithms: build_algorithms("", ""),
        home: home.to_path_buf(),
    }
}

fn files() -> FakeFiles {
    FakeFiles::default()
        .with(
            "/home",
            vec![
                FakeFile::file("b.txt", 1536, 1_765_549_800),
                FakeFile::dir("admin", 1_759_655_039),
                FakeFile::file(".profile", 10, 5),
                FakeFile::link("current", "/opt/v2"),
                FakeFile::dir("Zed", 7),
            ],
        )
        .with("/", vec![FakeFile::dir("home", 1), FakeFile::dir("fenced", 1)])
        .with("/fenced", vec![FakeFile::file("only by ls.txt", 3, 1)])
        .with("/it's $(x)", vec![FakeFile::file("f", 1, 1)])
}

fn options(exec: Exec, sftp: bool, files: FakeFiles) -> ServerOptions {
    ServerOptions { exec, sftp, files: Arc::new(Mutex::new(files)), ..ServerOptions::password("pw") }
}

fn names(entries: &[FileEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

async fn link(server: &TestServer, dir: &Path) -> RemoteLink {
    let (verifier, _) = trusting(dir);
    RemoteLink::connect(&spec(server.port, "pw", dir), verifier).await.expect("connects")
}

#[tokio::test]
async fn sftp_lists_a_folder_with_sizes_and_times() {
    let server = TestServer::start(options(Exec::Bash, true, files())).await;
    let tmp = tempfile::tempdir().unwrap();
    let link = link(&server, tmp.path()).await;
    assert!(link.has_sftp() && !link.is_tmsh() && !link.is_closed());
    assert_eq!(server.sftp_started(), 1);
    assert_eq!(server.commands(), ["echo __NEXUS_SHELL_OK__"]);

    let entries = link.list(" /home/ ").await.unwrap();
    assert_eq!(names(&entries), ["..", "admin", "Zed", ".profile", "b.txt", "current"]);
    assert_eq!(entries[0].path, "/");
    let admin = &entries[1];
    assert_eq!((admin.is_dir, admin.size, admin.modified, admin.path.as_str()), (true, 0, Some(1_759_655_039), "/home/admin"));
    let b = &entries[4];
    assert_eq!((b.is_dir, b.size, b.modified), (false, 1536, Some(1_765_549_800)));
    assert_eq!(b.modified_text, None);
    // A link is not followed: no folder, and its name is its own.
    let current = &entries[5];
    assert_eq!((current.is_dir, current.path.as_str()), (false, "/home/current"));

    // The root has no parent; a child of the root has one slash.
    let root = link.list("/").await.unwrap();
    assert_eq!(names(&root), ["fenced", "home"]);
    assert_eq!(root[1].path, "/home");
    // Nothing went through the shell.
    assert_eq!(server.commands().len(), 1);
    link.close().await;
}

#[tokio::test]
async fn a_folder_sftp_refuses_is_asked_of_the_shell() {
    let mut fs = files();
    fs.sftp_denied.push("/fenced".into());
    let server = TestServer::start(options(Exec::Bash, true, fs)).await;
    let tmp = tempfile::tempdir().unwrap();
    let link = link(&server, tmp.path()).await;
    let entries = link.list("/fenced").await.unwrap();
    assert_eq!(names(&entries), ["..", "only by ls.txt"]);
    assert_eq!(entries[1].modified_text.as_deref(), Some("Dec 12 14:30"));
    assert_eq!(server.commands().last().unwrap(), &ls_command("/fenced"));
    // SFTP is still the road for the others.
    assert_eq!(names(&link.list("/home").await.unwrap()).len(), 6);
    assert_eq!(server.commands().len(), 2);
}

#[tokio::test]
async fn a_folder_that_is_not_there_is_an_error_and_no_row() {
    let server = TestServer::start(options(Exec::Bash, true, files())).await;
    let tmp = tempfile::tempdir().unwrap();
    let link = link(&server, tmp.path()).await;
    // SFTP's reason, though `ls` was asked too.
    let error = link.list("/nope").await.unwrap_err().to_string();
    assert!(error.starts_with("Cannot open /nope: "), "{error}");
    assert!(error.contains("No such file"), "{error}");
    assert_eq!(server.commands().last().unwrap(), &ls_command("/nope"));
    // The connection is none the worse.
    assert!(!link.is_closed());
    assert!(link.list("/home").await.is_ok());
}

#[tokio::test]
async fn without_sftp_the_shell_lists_and_its_errors_are_errors() {
    let mut fs = files();
    fs.denied.push("/root".into());
    let server = TestServer::start(options(Exec::Bash, false, fs)).await;
    let tmp = tempfile::tempdir().unwrap();
    let link = link(&server, tmp.path()).await;
    assert!(!link.has_sftp() && !link.is_tmsh());
    assert_eq!(server.sftp_started(), 0);

    let entries = link.list("home").await.unwrap();
    assert_eq!(names(&entries), ["..", "admin", "Zed", ".profile", "b.txt", "current -> /opt/v2"]);
    let b = &entries[4];
    assert_eq!((b.size, b.modified, b.modified_text.as_deref()), (1536, None, Some("Dec 12 14:30")));
    assert!(entries[1].is_dir);

    assert_eq!(
        link.list("/nope").await.unwrap_err().to_string(),
        "ls: cannot access '/nope': No such file or directory"
    );
    assert_eq!(
        link.list("/root").await.unwrap_err().to_string(),
        "ls: cannot open directory '/root': Permission denied"
    );
    // A name the shell would read is one word.
    assert_eq!(names(&link.list("/it's $(x)").await.unwrap()), ["..", "f"]);
    assert_eq!(server.commands().last().unwrap(), &ls_command("/it's $(x)"));
}

#[tokio::test]
async fn an_f5_is_read_through_bash_and_sftp_is_not_tried() {
    let server = TestServer::start(options(Exec::Tmsh { bash: true }, true, files())).await;
    let tmp = tempfile::tempdir().unwrap();
    let link = link(&server, tmp.path()).await;
    assert!(link.is_tmsh() && !link.has_sftp());
    assert_eq!(server.sftp_started(), 0);

    let entries = link.list("/home").await.unwrap();
    assert_eq!(names(&entries), ["..", "admin", "Zed", ".profile", "b.txt", "current -> /opt/v2"]);
    let commands = server.commands();
    assert_eq!(commands[0], "echo __NEXUS_SHELL_OK__");
    assert_eq!(commands[1], "run util bash -c \"echo __NEXUS_SHELL_OK__\"");
    assert!(commands[2].starts_with("run util bash -c \"echo ") && commands[2].ends_with(" | base64 -d | bash\""), "{}", commands[2]);
    assert!(!commands[2].contains("/home"));

    // Bash is asked about once for the connection.
    link.list("/").await.unwrap();
    assert_eq!(server.commands().len(), 4);
    assert_eq!(
        link.list("/nope").await.unwrap_err().to_string(),
        "ls: cannot access '/nope': No such file or directory"
    );
    let out = link.run("echo hello").await.unwrap();
    assert_eq!((out.stdout.as_str(), out.status), ("hello\n", Some(0)));
}

#[tokio::test]
async fn an_f5_user_without_bash_gets_darts_error() {
    let server = TestServer::start(options(Exec::Tmsh { bash: false }, true, files())).await;
    let tmp = tempfile::tempdir().unwrap();
    let link = link(&server, tmp.path()).await;
    assert!(link.is_tmsh());
    let expected = "Bash access denied on this node: the tmsh user is not allowed to run \"run util bash\" \
                    (Syntax Error: \"bash\" is not available to this user). File transfer needs bash or SFTP access.";
    assert_eq!(link.list("/home").await.unwrap_err().to_string(), expected);
    // Asked once; the answer is kept.
    assert_eq!(link.list("/").await.unwrap_err().to_string(), expected);
    assert_eq!(server.commands().len(), 2);
}

#[tokio::test]
async fn a_server_that_runs_no_commands_still_has_sftp() {
    let server = TestServer::start(options(Exec::Refused, true, files())).await;
    let tmp = tempfile::tempdir().unwrap();
    let link = link(&server, tmp.path()).await;
    assert!(link.has_sftp() && !link.is_tmsh());
    assert_eq!(names(&link.list("/home").await.unwrap()).len(), 6);
    // And what SFTP refuses has SFTP's reason.
    let error = link.list("/nope").await.unwrap_err().to_string();
    assert!(error.starts_with("Cannot open /nope: "), "{error}");
}

#[tokio::test]
async fn a_folder_that_never_comes_is_an_error_after_the_limit() {
    for sftp in [true, false] {
        let mut fs = files();
        fs.hang.push("/slow".into());
        let server = TestServer::start(options(Exec::Bash, sftp, fs)).await;
        let tmp = tempfile::tempdir().unwrap();
        let link = link(&server, tmp.path()).await;
        let started = std::time::Instant::now();
        let error = link.list_within("/slow", Duration::from_secs(1)).await.unwrap_err().to_string();
        assert_eq!(error, "127.0.0.1 did not list /slow within 1 s");
        assert!(started.elapsed() < Duration::from_secs(5));
        // The shell road is still open for another folder.
        if !sftp {
            assert!(link.list("/home").await.is_ok());
        }
    }
}

#[tokio::test]
async fn a_huge_folder_is_listed_whole() {
    let many: Vec<FakeFile> = (0..5000).map(|i| FakeFile::file(&format!("file-{i:05}.log"), i, 1)).collect();
    for sftp in [true, false] {
        let server = TestServer::start(options(Exec::Bash, sftp, files().with("/var/log", many.clone()))).await;
        let tmp = tempfile::tempdir().unwrap();
        let link = link(&server, tmp.path()).await;
        let entries = link.list("/var/log").await.unwrap();
        assert_eq!(entries.len(), 5001);
        assert_eq!(entries[1].name, "file-00000.log");
        assert_eq!((entries[5000].name.as_str(), entries[5000].size), ("file-04999.log", 4999));
    }
}

#[tokio::test]
async fn a_wrong_password_and_a_refused_key_are_errors_without_the_password() {
    let server = TestServer::start(options(Exec::Bash, true, files())).await;
    let tmp = tempfile::tempdir().unwrap();
    let (verifier, prompter) = trusting(tmp.path());
    let Err(error) = RemoteLink::connect(&spec(server.port, "wrong-secret", tmp.path()), verifier).await else {
        panic!("connected with a wrong password")
    };
    let error = error.to_string();
    assert!(error.to_lowercase().contains("authentication"), "{error}");
    assert!(!error.contains("wrong-secret"), "{error}");
    // The question is the explorer's: it names no tab.
    assert_eq!(prompter.prompts.lock().unwrap()[0].session, None);

    let rejecting = Arc::new(Scripted { decision: HostKeyDecision::Reject, prompts: Mutex::new(Vec::new()) });
    let verifier = verifier_of(tmp.path(), rejecting);
    let tried = server.auth_attempts().len();
    let Err(error) = RemoteLink::connect(&spec(server.port, "pw", tmp.path()), verifier).await else {
        panic!("connected with a refused host key")
    };
    assert_eq!(error.to_string(), format!("Host key for 127.0.0.1:{} was rejected.", server.port));
    // No login was tried after the refusal.
    assert_eq!(server.auth_attempts().len(), tried);

    let Err(error) = RemoteLink::connect(&spec(1, "pw", tmp.path()), trusting(tmp.path()).0).await else {
        panic!("connected to nothing")
    };
    assert!(error.to_string().starts_with("Direct connection to 127.0.0.1 failed: "), "{error}");
}

/// A server that takes the key and then never answers the login would
/// keep a pane, and every pane waiting behind it, for ever.
#[tokio::test]
async fn a_login_that_gets_no_answer_is_an_error_after_the_limit() {
    let slow = ServerOptions { auth_delay: Some(Duration::from_secs(30)), ..options(Exec::Bash, true, files()) };
    let server = TestServer::start(slow).await;
    let tmp = tempfile::tempdir().unwrap();
    let (verifier, _) = trusting(tmp.path());
    let began = std::time::Instant::now();
    let Err(error) = RemoteLink::connect_within(&spec(server.port, "pw", tmp.path()), verifier, Duration::from_millis(300)).await
    else {
        panic!("connected to a server that does not answer")
    };
    assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
    let error = error.to_string();
    assert!(error.contains("did not answer the login in time"), "{error}");
    assert!(!error.contains("pw"), "{error}");
}

fn verifier_of(dir: &Path, prompter: Arc<dyn Prompter>) -> Arc<HostKeyVerifier> {
    verifier(dir, prompter)
}

#[tokio::test]
async fn an_abandoned_connect_withdraws_its_question() {
    let server = TestServer::start(options(Exec::Bash, true, files())).await;
    let tmp = tempfile::tempdir().unwrap();
    let silent = Arc::new(Silent::default());
    let verifier = verifier(tmp.path(), silent.clone());
    let spec = spec(server.port, "pw", tmp.path());
    let connecting = tokio::spawn(async move { RemoteLink::connect(&spec, verifier).await.map(|_| ()) });
    for _ in 0..200 {
        if !silent.waiting.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(silent.waiting.lock().unwrap().len(), 1);
    connecting.abort();
    let _ = connecting.await;
    for _ in 0..200 {
        if !silent.cancelled.lock().unwrap().is_empty() && server.connections_ended() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(silent.cancelled.lock().unwrap().len(), 1);
    assert_eq!(server.connections_ended(), 1);
    assert!(server.logins().is_empty());
}

// ---- through the workspace: one connection for a node ----

mod through_the_workspace {
    use super::*;
    use nexus_core::files::NodeTarget;
    use nexus_core::paths::AppPaths;
    use nexus_core::sessions::model::{JumpHostMode, SessionProfile};
    use nexus_core::workspace::{Workspace, WorkspaceConfig};

    fn workspace(dir: &Path, prompter: Arc<dyn Prompter>) -> Workspace {
        Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(dir, &dir.join("Documents")),
            prompter,
            runtime: Some(tokio::runtime::Handle::current()),
        })
    }

    fn trust() -> Arc<Scripted> {
        Arc::new(Scripted { decision: HostKeyDecision::TrustOnce, prompts: Mutex::new(Vec::new()) })
    }

    fn profile(id: &str, name: &str, port: u16) -> SessionProfile {
        let mut p = SessionProfile::new(id.to_string(), name.to_string(), chrono::Local::now().naive_local());
        p.host = "127.0.0.1".into();
        p.port = port;
        p.username = "admin".into();
        p.password = "pw".into();
        p
    }

    #[tokio::test]
    async fn the_nodes_are_this_computer_and_the_saved_ssh_sessions() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = workspace(tmp.path(), trust());
        assert_eq!(ws.explorer_nodes().len(), 1);
        assert!(ws.explorer_nodes()[0].is_local());
        {
            let sessions = ws.sessions();
            let mut manager = sessions.lock().unwrap();
            manager.create_session(profile("sess_a", "lab-a", 2201)).unwrap();
            // Two sessions that are each other's jump host.
            let mut b = profile("sess_b", "lab-b", 2202);
            b.jump_host_mode = JumpHostMode::ExistingSession;
            b.jump_session_id = Some("sess_c".into());
            manager.create_session(b).unwrap();
            let mut c = profile("sess_c", "lab-c", 2203);
            c.jump_host_mode = JumpHostMode::ExistingSession;
            c.jump_session_id = Some("sess_b".into());
            manager.create_session(c).unwrap();
        }
        let nodes = ws.explorer_nodes();
        let labels: Vec<_> = nodes.iter().map(|n| n.label()).collect();
        assert_eq!(labels, ["Local", "lab-a", "lab-b", "lab-c"]);
        let a = ws.node_for_session("sess_a").unwrap();
        assert!(a.same_target(&nodes[1]));
        assert_eq!(a.link_key().unwrap(), "127.0.0.1|2201|admin|sess_a");
        // The circle is left out: lab-b is reached directly.
        let NodeTarget::Ssh { spec, .. } = &nodes[2] else { panic!() };
        assert!(spec.jump.is_none());
        assert!(ws.node_for_session("nope").is_none());
        assert!(ws.node_for_session("sess_local_default").is_none());
        assert_eq!(ws.default_local_dir(), tmp.path().to_string_lossy());
    }

    #[tokio::test]
    async fn this_computers_folders_are_listed_and_a_missing_one_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("docs")).unwrap();
        std::fs::write(tmp.path().join("docs").join("a.txt"), b"abc").unwrap();
        let ws = workspace(tmp.path(), trust());
        let dir = tmp.path().join("docs").to_string_lossy().into_owned();
        let entries = ws.list_dir(&NodeTarget::Local, &dir).await.unwrap();
        assert_eq!(names(&entries), ["..", "a.txt"]);
        let missing = tmp.path().join("gone").to_string_lossy().into_owned();
        assert!(ws.list_dir(&NodeTarget::Local, &missing).await.unwrap_err().to_string().starts_with("Cannot open "));
    }

    #[tokio::test]
    async fn two_panes_asking_at_once_share_one_connection() {
        let server = TestServer::start(options(Exec::Bash, true, files())).await;
        let tmp = tempfile::tempdir().unwrap();
        let prompter = trust();
        let ws = workspace(tmp.path(), prompter.clone());
        let node = ws.custom_node("127.0.0.1", Some(server.port), "admin", "pw");
        let (home, root) = tokio::join!(ws.list_dir(&node, "/home"), ws.list_dir(&node, "/"));
        assert_eq!(names(&home.unwrap()).len(), 6);
        assert_eq!(names(&root.unwrap()), ["fenced", "home"]);
        assert_eq!(server.logins().len(), 1);
        assert_eq!(prompter.prompts.lock().unwrap().len(), 1);
        // And a later one, from another copy of the node.
        let again = ws.custom_node("127.0.0.1", Some(server.port), "admin", "other password, same node");
        ws.list_dir(&again, "/home").await.unwrap();
        assert_eq!(server.logins().len(), 1);

        // Retry lets it go: a new login.
        ws.forget_remote(&node);
        ws.list_dir(&node, "/home").await.unwrap();
        assert_eq!(server.logins().len(), 2);

        // Leaving says goodbye on what is still held.
        ws.close_all_and_flush().await;
        for _ in 0..300 {
            if server.connections_ended() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(server.connections_ended(), 2);
    }

    #[tokio::test]
    async fn a_failed_connection_is_tried_again_by_the_next_listing() {
        let server = TestServer::start(options(Exec::Bash, true, files())).await;
        let tmp = tempfile::tempdir().unwrap();
        let ws = workspace(tmp.path(), trust());
        let wrong = ws.custom_node("127.0.0.1", Some(server.port), "admin", "not-the-password");
        let error = ws.list_dir(&wrong, "/home").await.unwrap_err().to_string();
        assert!(error.to_lowercase().contains("authentication"), "{error}");
        assert!(!error.contains("not-the-password"));
        // The same node with the right password (Edit Credentials keeps
        // the user, so it is the same place).
        ws.forget_remote(&wrong);
        let right = wrong.with_credentials("admin", "pw");
        assert!(right.same_target(&wrong));
        assert_eq!(names(&ws.list_dir(&right, "/home").await.unwrap()).len(), 6);
    }

    #[tokio::test]
    async fn a_pane_that_leaves_while_the_key_is_asked_withdraws_the_question() {
        let server = TestServer::start(options(Exec::Bash, true, files())).await;
        let tmp = tempfile::tempdir().unwrap();
        let silent = Arc::new(Silent::default());
        let ws = workspace(tmp.path(), silent.clone());
        let node = ws.custom_node("127.0.0.1", Some(server.port), "admin", "pw");
        {
            let listing = ws.list_dir(&node, "/home");
            tokio::pin!(listing);
            let asked = async {
                while silent.waiting.lock().unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            tokio::select! {
                _ = &mut listing => panic!("listed without an answer"),
                _ = asked => {}
            }
            // The pane goes: its future is dropped here.
        }
        for _ in 0..300 {
            if !silent.cancelled.lock().unwrap().is_empty() && server.connections_ended() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(silent.cancelled.lock().unwrap().len(), 1);
        assert_eq!(server.connections_ended(), 1);
        assert!(server.logins().is_empty());
    }
}

// ---- changing what a folder holds ----

mod changes {
    use super::*;
    use nexus_core::files::NodeTarget;
    use nexus_core::paths::AppPaths;
    use nexus_core::workspace::{Workspace, WorkspaceConfig};

    /// SFTP, the shell alone, and tmsh.
    fn roads() -> [(Exec, bool); 3] {
        [(Exec::Bash, true), (Exec::Bash, false), (Exec::Tmsh { bash: true }, false)]
    }

    fn tree() -> FakeFiles {
        FakeFiles::default()
            .with("/", vec![FakeFile::dir("w", 1)])
            .with("/w", vec![FakeFile::file("a.txt", 1, 1), FakeFile::dir("d", 1), FakeFile::link("to-d", "/w/d")])
            .with("/w/d", vec![FakeFile::file("inside", 1, 1), FakeFile::dir("deep", 1)])
            .with("/w/d/deep", vec![FakeFile::file("x", 1, 1)])
    }

    struct Lab {
        server: TestServer,
        ws: Workspace,
        node: NodeTarget,
        _tmp: tempfile::TempDir,
    }

    async fn lab(exec: Exec, sftp: bool, files: FakeFiles) -> Lab {
        let server = TestServer::start(options(exec, sftp, files)).await;
        let tmp = tempfile::tempdir().unwrap();
        let prompter = Arc::new(Scripted { decision: HostKeyDecision::TrustOnce, prompts: Mutex::new(Vec::new()) });
        let ws = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(tmp.path(), &tmp.path().join("Documents")),
            prompter,
            runtime: Some(tokio::runtime::Handle::current()),
        });
        let node = ws.custom_node("127.0.0.1", Some(server.port), "admin", "pw");
        Lab { server, ws, node, _tmp: tmp }
    }

    async fn there(lab: &Lab, dir: &str) -> Vec<String> {
        let entries = lab.ws.list_dir(&lab.node, dir).await.unwrap();
        entries.into_iter().map(|e| e.name).filter(|n| n != "..").map(|n| n.split(" -> ").next().unwrap().to_string()).collect()
    }

    #[tokio::test]
    async fn things_are_made_renamed_and_removed_on_every_road() {
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, tree()).await;
            let (ws, node) = (&lab.ws, &lab.node);
            ws.create_file(node, "/w", " new.txt ").await.unwrap();
            ws.create_dir(node, "/w", "sub").await.unwrap();
            assert_eq!(there(&lab, "/w").await, ["d", "sub", "a.txt", "new.txt", "to-d"], "sftp {sftp}");
            ws.rename_entry(node, "/w/a.txt", "b.txt").await.unwrap();
            ws.rename_entry(node, "/w/b.txt", "b.txt").await.unwrap();
            ws.delete_entry(node, "/w/new.txt", false).await.unwrap();
            // A link to a folder goes; the folder stays as it was.
            ws.delete_entry(node, "/w/to-d", false).await.unwrap();
            assert_eq!(there(&lab, "/w/d").await, ["deep", "inside"]);
            ws.delete_entry(node, "/w/d", true).await.unwrap();
            assert_eq!(there(&lab, "/w").await, ["sub", "b.txt"]);
        }
    }

    #[tokio::test]
    async fn a_taken_name_and_a_missing_thing_are_refused() {
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, tree()).await;
            let (ws, node) = (&lab.ws, &lab.node);
            let text = |r: Result<(), nexus_core::files::FilesError>| r.unwrap_err().to_string();
            assert_eq!(text(ws.create_file(node, "/w", "a.txt").await), "'a.txt' already exists.");
            assert_eq!(text(ws.create_dir(node, "/w", "d").await), "'d' already exists.");
            assert_eq!(text(ws.rename_entry(node, "/w/a.txt", "d").await), "'d' already exists.");
            assert_eq!(text(ws.rename_entry(node, "/w/gone", "z").await), "'gone' no longer exists.");
            assert_eq!(text(ws.delete_entry(node, "/w/gone", false).await), "'gone' no longer exists.");
            assert_eq!(text(ws.create_file(node, "/w", "a/b").await), "A name cannot contain / or \\.");
            assert_eq!(there(&lab, "/w").await, ["d", "a.txt", "to-d"]);
        }
    }

    #[tokio::test]
    async fn a_refusal_of_the_node_is_an_error_with_its_reason() {
        for (exec, sftp) in roads() {
            let mut files = tree();
            files.read_only.push("/w".into());
            let lab = lab(exec, sftp, files).await;
            let (ws, node) = (&lab.ws, &lab.node);
            for result in [
                ws.create_file(node, "/w", "n").await,
                ws.create_dir(node, "/w", "n").await,
                ws.rename_entry(node, "/w/a.txt", "n").await,
                ws.delete_entry(node, "/w/a.txt", false).await,
                ws.delete_entry(node, "/w/d", true).await,
            ] {
                let error = result.unwrap_err().to_string();
                assert!(error.contains("Permission denied"), "{error}");
                assert!(!error.starts_with("rm: ") && !error.contains("__NEXUS"), "{error}");
            }
            assert_eq!(there(&lab, "/w").await, ["d", "a.txt", "to-d"]);
        }
    }

    #[tokio::test]
    async fn a_shell_that_does_not_say_how_it_ended_is_not_believed() {
        let mut files = tree();
        files.mute = true;
        let lab = lab(Exec::Tmsh { bash: true }, false, files).await;
        let error = lab.ws.create_dir(&lab.node, "/w", "n").await.unwrap_err().to_string();
        assert!(error.contains("did not say how the command ended"), "{error}");
    }

    #[tokio::test]
    async fn hostile_names_reach_the_shell_as_one_quoted_word() {
        let files = FakeFiles::default().with("/", vec![FakeFile::dir("w", 1)]).with("/w", vec![]);
        let lab = lab(Exec::Bash, false, files).await;
        let name = "-rf it's $(reboot) `id` \"q\"";
        lab.ws.create_dir(&lab.node, "/w", name).await.unwrap();
        assert_eq!(there(&lab, "/w").await, [name]);
        lab.ws.delete_entry(&lab.node, &format!("/w/{name}"), true).await.unwrap();
        let commands = lab.server.commands();
        let removal = commands.iter().find(|c| c.contains("rm -r ")).unwrap();
        assert!(removal.starts_with(r#"{ rm -r -- '/w/-rf it'\''s $(reboot) `id` "q"'; }"#), "{removal}");
    }

    #[tokio::test]
    async fn a_line_break_in_a_name_does_not_reach_another_file() {
        let files = FakeFiles::default()
            .with("/", vec![FakeFile::dir("w", 1)])
            .with("/w", vec![FakeFile::file("app.conf", 1, 1), FakeFile::file("app.conf\nbackup", 1, 1)]);
        let lab = lab(Exec::Tmsh { bash: true }, false, files).await;
        let entries = lab.ws.list_dir(&lab.node, "/w").await.unwrap();
        let odd = entries.iter().find(|e| e.name.contains("backup")).unwrap();
        lab.ws.delete_entry(&lab.node, &odd.path, false).await.unwrap();
        assert_eq!(there(&lab, "/w").await, ["app.conf"]);
    }

    #[tokio::test]
    async fn without_a_shell_a_folder_is_walked_over_sftp() {
        let lab = lab(Exec::Refused, true, tree()).await;
        lab.ws.delete_entry(&lab.node, "/w/d", true).await.unwrap();
        lab.ws.create_dir(&lab.node, "/w", "n").await.unwrap();
        assert_eq!(there(&lab, "/w").await, ["n", "a.txt", "to-d"]);
        assert!(lab.ws.list_dir(&lab.node, "/w/d/deep").await.is_err());
    }

    #[tokio::test]
    async fn the_root_is_not_removed() {
        let lab = lab(Exec::Bash, false, tree()).await;
        let error = lab.ws.delete_entry(&lab.node, "/", true).await.unwrap_err().to_string();
        assert!(!lab.server.commands().iter().any(|c| c.contains("rm ")), "{error}");
    }
}

mod transfers {
    use super::*;
    use nexus_core::files::NodeTarget;
    use nexus_core::files::transfer::{ConflictChoice, TransferEvent, TransferRequest, TransferSnapshot, TransferStatus};
    use nexus_core::paths::AppPaths;
    use nexus_core::workspace::{Workspace, WorkspaceConfig};
    use tokio::sync::mpsc::UnboundedReceiver;

    fn roads() -> [(Exec, bool); 3] {
        [(Exec::Bash, true), (Exec::Bash, false), (Exec::Tmsh { bash: true }, false)]
    }

    /// More than one chunk, and not all one byte.
    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    fn tree() -> FakeFiles {
        FakeFiles::default()
            .with("/", vec![FakeFile::dir("w", 1)])
            .with("/w", vec![FakeFile::dir("d", 1), FakeFile::dir("empty", 1), FakeFile::link("to-d", "/w/d")])
            .with("/w/d", vec![FakeFile::dir("deep", 1), FakeFile::link("to-deep", "/w/d/deep")])
            .with("/w/d/deep", vec![])
            .with("/w/empty", vec![])
            .with_file("/w/big.bin", &pattern(700_000))
            .with_file("/w/a.txt", b"alpha")
            .with_file("/w/d/inside", b"in")
            .with_file("/w/d/deep/x", b"xx")
    }

    struct Lab {
        ws: Workspace,
        node: NodeTarget,
        files: Arc<Mutex<FakeFiles>>,
        local: tempfile::TempDir,
        _tmp: tempfile::TempDir,
        _server: TestServer,
    }

    async fn lab(exec: Exec, sftp: bool, files: FakeFiles) -> Lab {
        let files = Arc::new(Mutex::new(files));
        let server = TestServer::start(ServerOptions { exec, sftp, files: files.clone(), ..ServerOptions::password("pw") }).await;
        let tmp = tempfile::tempdir().unwrap();
        let prompter = Arc::new(Scripted { decision: HostKeyDecision::TrustOnce, prompts: Mutex::new(Vec::new()) });
        let ws = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(tmp.path(), &tmp.path().join("Documents")),
            prompter,
            runtime: Some(tokio::runtime::Handle::current()),
        });
        let node = ws.custom_node("127.0.0.1", Some(server.port), "admin", "pw");
        Lab { ws, node, files, local: tempfile::tempdir().unwrap(), _tmp: tmp, _server: server }
    }

    fn entry(path: &str, is_dir: bool, size: u64) -> FileEntry {
        let name = path.rsplit(['/', '\\']).next().unwrap().to_string();
        FileEntry { name, path: path.to_string(), is_dir, size, modified: None, modified_text: None }
    }

    fn local_dir(lab: &Lab) -> String {
        lab.local.path().to_string_lossy().into_owned()
    }

    fn local_file(lab: &Lab, name: &str, bytes: &[u8]) -> String {
        let path = lab.local.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn request(items: Vec<FileEntry>, src: &NodeTarget, src_dir: &str, dst: &NodeTarget, dst_dir: &str, is_move: bool) -> TransferRequest {
        TransferRequest { items, src: src.clone(), src_dir: src_dir.into(), dst: dst.clone(), dst_dir: dst_dir.into(), is_move, owner: None }
    }

    /// Answers every name that is taken with `choice`, until the job ends.
    async fn settle(lab: &Lab, rx: &mut UnboundedReceiver<TransferEvent>, choice: ConflictChoice) -> TransferSnapshot {
        let wait = async {
            loop {
                match rx.recv().await.expect("events") {
                    TransferEvent::Finished(done) => return *done,
                    TransferEvent::Changed => {
                        for job in lab.ws.transfers() {
                            if let Some(conflict) = &job.conflict {
                                lab.ws.resolve_transfer_conflict(job.id, choice, false, &conflict.dest_path);
                            }
                        }
                    }
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(30), wait).await.expect("the job ends")
    }

    async fn run(lab: &Lab, request: TransferRequest, choice: ConflictChoice) -> TransferSnapshot {
        let mut rx = lab.ws.subscribe_transfers();
        lab.ws.enqueue_transfer(request);
        settle(lab, &mut rx, choice).await
    }

    fn node_bytes(lab: &Lab, path: &str) -> Vec<u8> {
        lab.files.lock().unwrap().read(path).unwrap()
    }

    fn no_leftovers(lab: &Lab) {
        let on_node: Vec<String> = lab.files.lock().unwrap().paths().into_iter().filter(|p| p.contains(".nexus-part")).collect();
        assert!(on_node.is_empty(), "left on the node: {on_node:?}");
        let here: Vec<String> = std::fs::read_dir(lab.local.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".nexus-part"))
            .collect();
        assert!(here.is_empty(), "left here: {here:?}");
    }

    #[tokio::test]
    async fn a_file_goes_down_and_up_on_every_road() {
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, tree()).await;
            let local = local_dir(&lab);
            let down = request(vec![entry("/w/big.bin", false, 700_000)], &lab.node, "/w", &NodeTarget::Local, &local, false);
            let done = run(&lab, down, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?} sftp {sftp}", done.error);
            assert_eq!(std::fs::read(lab.local.path().join("big.bin")).unwrap(), pattern(700_000), "sftp {sftp}");
            let made = local_file(&lab, "up.bin", &pattern(300_001));
            let up = request(vec![entry(&made, false, 300_001)], &NodeTarget::Local, &local, &lab.node, "/w", false);
            let done = run(&lab, up, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?} sftp {sftp}", done.error);
            assert_eq!(node_bytes(&lab, "/w/up.bin"), pattern(300_001), "sftp {sftp}");
            assert_eq!(done.result_summary(), format!("Copied 1 item(s) to {}:/w", lab.node.label()));
            no_leftovers(&lab);
        }
    }

    #[tokio::test]
    async fn a_tmsh_that_drops_what_it_is_sent_gets_the_file_in_pieces() {
        let mut files = tree();
        files.deaf_stdin = true;
        let lab = lab(Exec::Tmsh { bash: true }, false, files).await;
        let local = local_dir(&lab);
        let made = local_file(&lab, "up.bin", &pattern(150_000));
        let up = request(vec![entry(&made, false, 150_000)], &NodeTarget::Local, &local, &lab.node, "/w", false);
        let done = run(&lab, up, ConflictChoice::Skip).await;
        assert_eq!(done.status, TransferStatus::Completed, "{:?}", done.error);
        assert_eq!(node_bytes(&lab, "/w/up.bin"), pattern(150_000));
        no_leftovers(&lab);
    }

    #[tokio::test]
    async fn a_folder_comes_down_whole_without_following_links() {
        for (exec, sftp) in roads() {
            let mut files = tree();
            files.put("/w/d/a:b", b"colon".to_vec()).unwrap();
            let lab = lab(exec, sftp, files).await;
            let local = local_dir(&lab);
            let down = request(vec![entry("/w/d", true, 0)], &lab.node, "/w", &NodeTarget::Local, &local, false);
            let done = run(&lab, down, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?} sftp {sftp}", done.error);
            let at = lab.local.path().join("d");
            assert_eq!(std::fs::read(at.join("inside")).unwrap(), b"in");
            assert_eq!(std::fs::read(at.join("deep").join("x")).unwrap(), b"xx");
            assert!(!at.join("to-deep").exists(), "a link to a folder is not followed");
            assert_eq!(done.links, 1);
            if cfg!(windows) {
                assert_eq!(done.unnamed, 1);
                assert!(done.result_summary().contains("1 not valid on Windows"), "{}", done.result_summary());
            }
            no_leftovers(&lab);
        }
    }

    #[tokio::test]
    async fn a_name_that_is_taken_is_replaced_kept_beside_or_skipped() {
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, tree()).await;
            let local = local_dir(&lab);
            let src = |lab: &Lab| request(vec![entry("/w/a.txt", false, 5)], &lab.node, "/w", &NodeTarget::Local, &local, false);
            local_file(&lab, "a.txt", b"mine");
            let done = run(&lab, src(&lab), ConflictChoice::Skip).await;
            assert_eq!((done.status, done.skipped.len()), (TransferStatus::Completed, 1), "sftp {sftp}");
            assert_eq!(std::fs::read(lab.local.path().join("a.txt")).unwrap(), b"mine");
            run(&lab, src(&lab), ConflictChoice::KeepBoth).await;
            assert_eq!(std::fs::read(lab.local.path().join("a.txt")).unwrap(), b"mine");
            assert_eq!(std::fs::read(lab.local.path().join("a (1).txt")).unwrap(), b"alpha");
            run(&lab, src(&lab), ConflictChoice::Replace).await;
            assert_eq!(std::fs::read(lab.local.path().join("a.txt")).unwrap(), b"alpha");
            no_leftovers(&lab);
        }
    }

    #[tokio::test]
    async fn a_move_takes_the_source_only_after_the_copy_is_whole() {
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, tree()).await;
            let local = local_dir(&lab);
            let made = local_file(&lab, "m.bin", &pattern(1000));
            let up = request(vec![entry(&made, false, 1000)], &NodeTarget::Local, &local, &lab.node, "/w", true);
            let done = run(&lab, up, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?} sftp {sftp}", done.error);
            assert_eq!(node_bytes(&lab, "/w/m.bin"), pattern(1000));
            assert!(!std::path::Path::new(&made).exists(), "the source is gone");
            let down = request(vec![entry("/w/a.txt", false, 5)], &lab.node, "/w", &NodeTarget::Local, &local, true);
            let done = run(&lab, down, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?}", done.error);
            assert_eq!(std::fs::read(lab.local.path().join("a.txt")).unwrap(), b"alpha");
            assert!(lab.files.lock().unwrap().read("/w/a.txt").is_err(), "the node's copy is gone");
        }
    }

    #[tokio::test]
    async fn a_move_keeps_the_source_of_a_folder_that_did_not_all_arrive() {
        let lab = lab(Exec::Bash, true, tree()).await;
        let local = local_dir(&lab);
        let down = request(vec![entry("/w/d", true, 0)], &lab.node, "/w", &NodeTarget::Local, &local, true);
        let done = run(&lab, down, ConflictChoice::Skip).await;
        assert_eq!(done.status, TransferStatus::Completed, "{:?}", done.error);
        // The link to a folder was not carried, so the folder stays.
        assert_eq!(done.kept, 1);
        assert_eq!(node_bytes(&lab, "/w/d/inside"), b"in");
    }

    #[tokio::test]
    async fn a_copy_on_one_node_is_made_by_the_node() {
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, tree()).await;
            let same = request(vec![entry("/w/d", true, 0)], &lab.node, "/w", &lab.node, "/w/empty", false);
            let done = run(&lab, same, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?} sftp {sftp}", done.error);
            assert_eq!(node_bytes(&lab, "/w/empty/d/deep/x"), b"xx");
            assert_eq!(node_bytes(&lab, "/w/d/deep/x"), b"xx");
            let moved = request(vec![entry("/w/a.txt", false, 5)], &lab.node, "/w", &lab.node, "/w/empty", true);
            let done = run(&lab, moved, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?}", done.error);
            assert_eq!(node_bytes(&lab, "/w/empty/a.txt"), b"alpha");
            assert!(lab.files.lock().unwrap().read("/w/a.txt").is_err());
            no_leftovers(&lab);
        }
    }

    #[tokio::test]
    async fn a_file_cut_short_is_a_failure_and_leaves_nothing_under_its_name() {
        for (exec, sftp) in roads() {
            let mut files = tree();
            files.cut_reads_at = Some(1000);
            let lab = lab(exec, sftp, files).await;
            let local = local_dir(&lab);
            let down = request(vec![entry("/w/big.bin", false, 700_000)], &lab.node, "/w", &NodeTarget::Local, &local, false);
            let done = run(&lab, down, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Failed, "sftp {sftp}");
            assert!(done.error.is_some());
            assert!(!lab.local.path().join("big.bin").exists());
            no_leftovers(&lab);
            assert_eq!(done.retryable().len(), 1);
        }
    }

    #[tokio::test]
    async fn a_job_cancelled_in_the_queue_ends_at_once() {
        let lab = lab(Exec::Bash, true, tree()).await;
        let local = local_dir(&lab);
        let mut rx = lab.ws.subscribe_transfers();
        let job = |name: &str| request(vec![entry(name, false, 5)], &lab.node, "/w", &NodeTarget::Local, &local, false);
        let first = lab.ws.enqueue_transfer(job("/w/a.txt"));
        let second = lab.ws.enqueue_transfer(job("/w/big.bin"));
        lab.ws.cancel_transfer(second);
        let mut ended = Vec::new();
        while ended.len() < 2 {
            let event = tokio::time::timeout(Duration::from_secs(30), rx.recv()).await.expect("events").expect("open");
            if let TransferEvent::Finished(done) = event {
                ended.push((done.id, done.status));
            }
        }
        assert!(ended.contains(&(second, TransferStatus::Cancelled)), "{ended:?}");
        assert!(ended.contains(&(first, TransferStatus::Completed)), "{ended:?}");
        assert!(!lab.local.path().join("big.bin").exists());
    }

    #[tokio::test]
    async fn nothing_is_moved_into_itself_and_nothing_is_lost() {
        let lab = lab(Exec::Bash, true, tree()).await;
        let local = lab.local.path();
        let (x, sub) = (local.join("x"), local.join("x").join("sub"));
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(x.join("f.txt"), b"keep").unwrap();
        let (x_text, sub_text) = (x.to_string_lossy().into_owned(), sub.to_string_lossy().into_owned());
        let local_text = local_dir(&lab);
        for is_move in [true, false] {
            let job = request(vec![entry(&x_text, true, 0)], &NodeTarget::Local, &local_text, &NodeTarget::Local, &sub_text, is_move);
            let done = run(&lab, job, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Failed, "move {is_move}");
            assert!(done.error.unwrap().contains("into itself"), "move {is_move}");
            assert_eq!(std::fs::read(x.join("f.txt")).unwrap(), b"keep");
            assert!(!sub.join("x").exists());
        }
    }

    #[tokio::test]
    async fn replacing_a_folder_that_holds_the_item_is_refused() {
        let lab = lab(Exec::Bash, true, tree()).await;
        let data = lab.local.path().join("data");
        let inner = data.join("x").join("x");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("f.txt"), b"keep").unwrap();
        let (inner_text, outer) = (inner.to_string_lossy().into_owned(), data.to_string_lossy().into_owned());
        let from = data.join("x").to_string_lossy().into_owned();
        let job = request(vec![entry(&inner_text, true, 0)], &NodeTarget::Local, &from, &NodeTarget::Local, &outer, false);
        let done = run(&lab, job, ConflictChoice::Replace).await;
        assert_eq!(done.status, TransferStatus::Failed);
        assert!(done.error.unwrap().contains("holds the item"));
        assert_eq!(std::fs::read(inner.join("f.txt")).unwrap(), b"keep");
    }

    #[tokio::test]
    async fn a_file_really_called_nexus_part_is_carried_and_never_written_over() {
        let mut files = tree();
        files.put("/w/d/a.nexus-part", b"one".to_vec()).unwrap();
        files.put("/w/d/a", b"two".to_vec()).unwrap();
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, files.clone()).await;
            let down = request(vec![entry("/w/d", true, 0)], &lab.node, "/w", &NodeTarget::Local, &local_dir(&lab), false);
            let done = run(&lab, down, ConflictChoice::Skip).await;
            assert_eq!(done.status, TransferStatus::Completed, "{:?} sftp {sftp}", done.error);
            let at = lab.local.path().join("d");
            assert_eq!(std::fs::read(at.join("a.nexus-part")).unwrap(), b"one", "sftp {sftp}");
            assert_eq!(std::fs::read(at.join("a")).unwrap(), b"two", "sftp {sftp}");
        }
    }

    #[tokio::test]
    async fn names_that_differ_only_in_case_are_not_written_over_each_other_on_windows() {
        let mut files = tree();
        files.put("/w/d/Makefile", b"upper".to_vec()).unwrap();
        files.put("/w/d/makefile", b"lower".to_vec()).unwrap();
        let lab = lab(Exec::Bash, true, files).await;
        let down = request(vec![entry("/w/d", true, 0)], &lab.node, "/w", &NodeTarget::Local, &local_dir(&lab), true);
        let done = run(&lab, down, ConflictChoice::Skip).await;
        assert_eq!(done.status, TransferStatus::Completed, "{:?}", done.error);
        if cfg!(windows) {
            assert_eq!(done.unnamed, 1);
            // A move keeps its source when something did not come along.
            assert_eq!(done.kept, 1);
            assert_eq!(node_bytes(&lab, "/w/d/Makefile"), b"upper");
            assert_eq!(node_bytes(&lab, "/w/d/makefile"), b"lower");
        }
    }

    #[tokio::test]
    async fn a_file_that_gives_way_stays_until_the_new_one_is_whole() {
        // Replace of a file by a file: no step takes the old one first.
        let lab = lab(Exec::Bash, true, tree()).await;
        let old = lab.local.path().join("a.txt");
        std::fs::write(&old, b"old").unwrap();
        let down = request(vec![entry("/w/a.txt", false, 5)], &lab.node, "/w", &NodeTarget::Local, &local_dir(&lab), false);
        let done = run(&lab, down, ConflictChoice::Replace).await;
        assert_eq!(done.status, TransferStatus::Completed, "{:?}", done.error);
        assert_eq!(std::fs::read(&old).unwrap(), b"alpha");
        no_leftovers(&lab);
        // And one that was cut short leaves the old one as it was.
        let mut cut = tree();
        cut.cut_reads_at = Some(2);
        let lab = self::lab(Exec::Bash, true, cut).await;
        let old = lab.local.path().join("a.txt");
        std::fs::write(&old, b"old").unwrap();
        let down = request(vec![entry("/w/a.txt", false, 5)], &lab.node, "/w", &NodeTarget::Local, &local_dir(&lab), false);
        let done = run(&lab, down, ConflictChoice::Replace).await;
        assert_eq!(done.status, TransferStatus::Failed);
        assert_eq!(std::fs::read(&old).unwrap(), b"old");
    }

    // ---- text files, merge and copies to open ----

    use nexus_core::files::text::SaveError;

    #[tokio::test]
    async fn a_text_file_of_a_node_is_read_whole_on_every_road() {
        let files = tree().with_file("/w/crlf.txt", b"one\r\ntwo\r\n").with_file("/w/bin", &[0x41, 0, 0x42]).with_file("/w/latin", &[0xE9]);
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, files.clone()).await;
            let read = lab.ws.read_file_text(&lab.node, "/w/crlf.txt", "crlf.txt").await.unwrap();
            assert_eq!((read.text.as_str(), read.size), ("one\r\ntwo\r\n", 10), "sftp {sftp}");
            let said = lab.ws.read_file_text(&lab.node, "/w/bin", "bin").await.unwrap_err().0;
            assert_eq!(said, "'bin' is not a UTF-8 text file, so it cannot be edited here.", "sftp {sftp}");
            assert!(lab.ws.read_file_text(&lab.node, "/w/latin", "latin").await.is_err());
            assert_eq!(lab.ws.read_file_text(&lab.node, "/w/d", "d").await.unwrap_err().0, "'d' is a folder.");
        }
    }

    #[tokio::test]
    async fn bytes_of_a_node_file_are_read_for_a_compare_up_to_the_limit() {
        let files = tree().with_file("/w/bin", &[0x41, 0, 0x42]).with_file("/w/big", &vec![b'z'; 20 * 1024 * 1024 + 1]);
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, files.clone()).await;
            assert_eq!(lab.ws.read_bytes(&lab.node, "/w/bin", "bin").await.unwrap(), [0x41, 0, 0x42], "sftp {sftp}");
            assert_eq!(lab.ws.read_bytes(&lab.node, "/w/d", "d").await.unwrap_err().0, "'d' is a folder.");
        }
        let lab = lab(Exec::Bash, true, files).await;
        let said = lab.ws.read_bytes(&lab.node, "/w/big", "big").await.unwrap_err().0;
        assert_eq!(said, "'big' is too large to compare (20.0 MB, limit 20.0 MB).");
    }

    #[tokio::test]
    async fn a_file_over_the_limit_is_not_read() {
        let files = tree().with_file("/w/huge.log", &vec![b'x'; 10 * 1024 * 1024 + 1]).with_file("/w/limit.log", &vec![b'y'; 10 * 1024 * 1024]);
        let lab = lab(Exec::Bash, true, files).await;
        let said = lab.ws.read_file_text(&lab.node, "/w/huge.log", "huge.log").await.unwrap_err().0;
        assert!(said.starts_with("'huge.log' is 10.0 MB, over the 10 MiB the built-in viewer takes."), "{said}");
        assert_eq!(lab.ws.read_file_text(&lab.node, "/w/limit.log", "limit.log").await.unwrap().size, 10 * 1024 * 1024);
    }

    #[tokio::test]
    async fn a_save_puts_the_whole_text_in_the_file_and_leaves_nothing_beside_it() {
        let files = tree().with_file("/w/conf.txt", b"old\r\n");
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, files.clone()).await;
            let read = lab.ws.read_file_text(&lab.node, "/w/conf.txt", "conf.txt").await.unwrap();
            lab.ws.save_file_text(&lab.node, "/w/conf.txt", "new\r\nlines\r\n", Some(read.fingerprint)).await.unwrap();
            assert_eq!(node_bytes(&lab, "/w/conf.txt"), b"new\r\nlines\r\n", "sftp {sftp}");
            no_leftovers(&lab);
        }
    }

    #[tokio::test]
    async fn a_save_over_a_file_that_changed_asks_first() {
        let files = tree().with_file("/w/conf.txt", b"old");
        let lab = lab(Exec::Bash, true, files).await;
        let read = lab.ws.read_file_text(&lab.node, "/w/conf.txt", "conf.txt").await.unwrap();
        lab.files.lock().unwrap().put("/w/conf.txt", b"somebody else".to_vec()).unwrap();
        let result = lab.ws.save_file_text(&lab.node, "/w/conf.txt", "mine", Some(read.fingerprint)).await;
        assert_eq!(result, Err(SaveError::Changed));
        assert_eq!(node_bytes(&lab, "/w/conf.txt"), b"somebody else");
        lab.ws.save_file_text(&lab.node, "/w/conf.txt", "mine", None).await.unwrap();
        assert_eq!(node_bytes(&lab, "/w/conf.txt"), b"mine");
        no_leftovers(&lab);
    }

    #[tokio::test]
    async fn a_save_that_the_node_refuses_leaves_the_file_and_keeps_the_new_text() {
        let files = tree().with_file("/w/conf.txt", b"keep");
        let lab = lab(Exec::Bash, true, files).await;
        // The write over the file is refused.
        lab.files.lock().unwrap().denied.push("/w".to_string());
        let result = lab.ws.save_file_text(&lab.node, "/w/conf.txt", "lost", None).await;
        let Err(SaveError::Failed(error)) = result else { panic!("{result:?}") };
        lab.files.lock().unwrap().denied.clear();
        assert_eq!(node_bytes(&lab, "/w/conf.txt"), b"keep");
        // The new text stays whole beside it, and the message says where.
        let (_, kept) = error.0.split_once("The new text is kept whole in ").expect("says where");
        assert_eq!(node_bytes(&lab, kept.trim_end_matches('.')), b"lost");
    }

    #[tokio::test]
    async fn files_of_a_node_are_merged_by_the_node_with_a_line_break_between() {
        let files = tree().with_file("/w/one", b"A").with_file("/w/two", b"B\n").with_file("/w/three", b"");
        for (exec, sftp) in [(Exec::Bash, true), (Exec::Bash, false), (Exec::Tmsh { bash: true }, false)] {
            let lab = lab(exec, sftp, files.clone()).await;
            let paths = ["/w/two", "/w/one", "/w/three"].map(String::from).to_vec();
            lab.ws.merge_files(&lab.node, &paths, "/w", "out.txt").await.unwrap();
            assert_eq!(node_bytes(&lab, "/w/out.txt"), b"B\n\nA\n", "sftp {sftp}");
            no_leftovers(&lab);
            // The name is taken now.
            let again = lab.ws.merge_files(&lab.node, &paths, "/w", "out.txt").await.unwrap_err().0;
            assert_eq!(again, "'out.txt' already exists.");
            assert_eq!(node_bytes(&lab, "/w/out.txt"), b"B\n\nA\n");
        }
    }

    #[tokio::test]
    async fn a_merge_that_cannot_be_whole_leaves_no_result() {
        let files = tree().with_file("/w/one", b"A").with_file("/w/two", b"B");
        let lab = lab(Exec::Bash, true, files).await;
        let gone = ["/w/one", "/w/gone"].map(String::from).to_vec();
        assert_eq!(lab.ws.merge_files(&lab.node, &gone, "/w", "x").await.unwrap_err().0, "'gone' no longer exists.");
        let folder = ["/w/one", "/w/d"].map(String::from).to_vec();
        assert_eq!(lab.ws.merge_files(&lab.node, &folder, "/w", "x").await.unwrap_err().0, "'d' is not a file.");
        assert_eq!(lab.ws.merge_files(&lab.node, &["/w/one".to_string()], "/w", "a/b").await.unwrap_err().0, "A name cannot contain / or \\.");
        assert!(!lab.files.lock().unwrap().exists("/w/x"));
        no_leftovers(&lab);
    }

    #[tokio::test]
    async fn a_copy_to_open_is_whole_and_a_name_windows_cannot_hold_is_refused() {
        let files = tree().with_file("/w/a:b.txt", b"colon");
        for (exec, sftp) in roads() {
            let lab = lab(exec, sftp, files.clone()).await;
            let path = lab.ws.download_copy(&lab.node, "/w/big.bin", "big.bin").await.unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), pattern(700_000), "sftp {sftp}");
            assert!(path.starts_with(nexus_core::files::text::open_root()));
            assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "no part is left");
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
            let said = lab.ws.download_copy(&lab.node, "/w/a:b.txt", "a:b.txt").await.unwrap_err().0;
            assert_eq!(said, "'a:b.txt' has a name Windows cannot give a file.");
            assert!(lab.ws.download_copy(&lab.node, "/w/d", "d").await.is_err());
        }
    }
}

mod archives {
    use super::*;
    use nexus_core::files::NodeTarget;
    use nexus_core::files::archive::{ArchiveFormat, ArchiveKind, Progress};
    use nexus_core::paths::AppPaths;
    use nexus_core::workspace::{Workspace, WorkspaceConfig};

    struct Lab {
        server: TestServer,
        ws: Workspace,
        node: NodeTarget,
        _tmp: tempfile::TempDir,
    }

    async fn lab(exec: Exec, files: FakeFiles) -> Lab {
        let files = Arc::new(Mutex::new(files));
        let server = TestServer::start(ServerOptions { exec, sftp: false, files, ..ServerOptions::password("pw") }).await;
        let tmp = tempfile::tempdir().unwrap();
        let prompter = Arc::new(Scripted { decision: HostKeyDecision::TrustOnce, prompts: Mutex::new(Vec::new()) });
        let ws = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(tmp.path(), &tmp.path().join("Documents")),
            prompter,
            runtime: Some(tokio::runtime::Handle::current()),
        });
        let node = ws.custom_node("127.0.0.1", Some(server.port), "admin", "pw");
        Lab { server, ws, node, _tmp: tmp }
    }

    fn files() -> FakeFiles {
        FakeFiles::default().with("/", vec![FakeFile::dir("w", 1)]).with("/w", vec![FakeFile::file("a.txt", 1, 1)])
    }

    type Seen = Arc<Mutex<Vec<Progress>>>;

    fn collect() -> (Seen, impl FnMut(Progress) + Send + 'static) {
        let seen: Seen = Arc::default();
        let sink = seen.clone();
        (seen, move |p| sink.lock().unwrap().push(p))
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    fn roads() -> [Exec; 2] {
        [Exec::Bash, Exec::Tmsh { bash: true }]
    }

    /// The commands of the jobs, as the node got them (through tmsh they
    /// are what the bash behind it got).
    fn archive_commands(lab: &Lab) -> Vec<String> {
        lab.server.commands().into_iter().filter(|c| c.contains("nexus-part") || c.contains("mkdir -- ")).collect()
    }

    #[tokio::test]
    async fn a_compress_reads_the_checkpoints_and_ends_with_everything_done() {
        for exec in roads() {
            let mut fake = files();
            fake.archive_stats = "entries 4\nbytes 204800\ncheckpoint\n".into();
            fake.archive_out = "a\nd/\nd/b\n__NEXUS_CP__\n__NEXUS_CP__\n".into();
            let lab = lab(exec, fake).await;
            let (seen, on) = collect();
            lab.ws.compress(&lab.node, "/w", &names(&["a b", "it's"]), "o.tar.gz", ArchiveFormat::TarGz, on).await.unwrap();
            let seen = seen.lock().unwrap();
            assert_eq!((seen[0].entries_total, seen[0].bytes_total), (Some(4), Some(204800)));
            assert!(seen.iter().any(|p| p.current == "d/b" && p.entries_done == 3));
            // Two checkpoints of 10 records each are 204800 bytes: held at 99%.
            assert!(seen.iter().any(|p| p.bytes_done == 202752));
            let end = seen.last().unwrap();
            assert_eq!((end.entries_done, end.bytes_done, end.fraction()), (4, 204800, Some(1.0)));
            // Through tmsh the command is in base64: the plain shell's is read.
            if exec == Exec::Bash {
                let commands = archive_commands(&lab);
                assert_eq!(commands.len(), 1, "{commands:?}");
                let command = &commands[0];
                assert!(command.contains("tar -czv --checkpoint=10 --checkpoint-action=echo=__NEXUS_CP__ -f '"), "{command}");
                assert!(command.contains("'a b' 'it'\\''s'"), "{command}");
                assert!(command.contains("mv -- '") && command.contains("' 'o.tar.gz'"), "{command}");
            }
        }
    }

    #[tokio::test]
    async fn a_compress_without_checkpoints_counts_entries() {
        let mut fake = files();
        fake.archive_stats = "entries 2\nbytes 500\n".into();
        fake.archive_out = "x\ny\n".into();
        let lab = lab(Exec::Bash, fake).await;
        let (seen, on) = collect();
        lab.ws.compress(&lab.node, "/w", &names(&["x", "y"]), "o.zip", ArchiveFormat::Zip, on).await.unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!((seen[0].entries_total, seen[0].bytes_total), (Some(2), None));
        assert_eq!(seen[1].fraction(), Some(0.5));
        assert!(archive_commands(&lab)[0].contains("zip -r '"));
    }

    #[tokio::test]
    async fn a_tool_that_fails_says_so_and_a_missing_tool_is_named() {
        let mut fake = files();
        fake.archive_out = "tar: /w/a: Cannot open: Permission denied\n".into();
        fake.archive_status = 2;
        let lab1 = lab(Exec::Bash, fake).await;
        let (_, on) = collect();
        let error = lab1.ws.compress(&lab1.node, "/w", &names(&["a"]), "o.tar.gz", ArchiveFormat::TarGz, on).await.unwrap_err().to_string();
        assert_eq!(error, "tar: /w/a: Cannot open: Permission denied");

        let mut fake = files();
        fake.archive_out = "sh: 1: zip: not found\n".into();
        fake.archive_status = 127;
        let lab2 = lab(Exec::Tmsh { bash: true }, fake).await;
        let (_, on) = collect();
        let error = lab2.ws.compress(&lab2.node, "/w", &names(&["a"]), "o.zip", ArchiveFormat::Zip, on).await.unwrap_err().to_string();
        assert_eq!(error, "'zip' is not installed on this node.");
    }

    #[tokio::test]
    async fn a_command_that_never_says_how_it_ended_is_an_error() {
        let mut fake = files();
        fake.archive_out = "a\n".into();
        fake.archive_cut = true;
        let lab = lab(Exec::Bash, fake).await;
        let (_, on) = collect();
        let error = lab.ws.compress(&lab.node, "/w", &names(&["a"]), "o.tar.gz", ArchiveFormat::TarGz, on).await.unwrap_err().to_string();
        assert_eq!(error, "The command did not finish: a");
        assert_eq!(lab.ws.archive_jobs(), 0);
    }

    #[tokio::test]
    async fn an_extract_makes_the_folder_and_reports_the_entries() {
        let mut fake = files();
        fake.archive_out = "x/\nx/f.txt\n".into();
        let lab = lab(Exec::Bash, fake).await;
        let (seen, on) = collect();
        lab.ws.extract(&lab.node, "/w/a b.tar.gz", "/w", "out dir", ArchiveKind::TarGz, on).await.unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.iter().map(|p| p.current.as_str()).collect::<Vec<_>>(), ["", "x", "x/f.txt", ""]);
        assert_eq!(seen.last().unwrap().entries_done, 2);
        let command = archive_commands(&lab).remove(0);
        let (body, marker) = command.rsplit_once(" ) 2>&1; rc=$?; echo; echo \"__NEXUS_RC_").expect("a marker of its own");
        assert_eq!(body, "( mkdir -- '/w/out dir' || exit 1; tar -xzvf '/w/a b.tar.gz' -C '/w/out dir' || { rc=$?; rm -rf -- '/w/out dir'; exit $rc; }");
        assert!(marker.ends_with("__$rc\"") && marker.len() == 16 + "__$rc\"".len(), "{marker}");
    }

    #[tokio::test]
    async fn a_file_called_like_the_marker_does_not_say_the_command_ended() {
        let mut fake = files();
        // The output has what looks like the end, and the command is cut off after it.
        fake.archive_out = "__NEXUS_RC__0\nx__NEXUS_RC__0\n__NEXUS_RC_0000000000000000__0\n".into();
        fake.archive_cut = true;
        let lab = lab(Exec::Bash, fake).await;
        let (_, on) = collect();
        let error = lab.ws.compress(&lab.node, "/w", &names(&["a"]), "o.tar.gz", ArchiveFormat::TarGz, on).await.unwrap_err().to_string();
        assert!(error.starts_with("The command did not finish: "), "{error}");
    }

    #[tokio::test]
    async fn an_extract_through_tmsh_works_too() {
        let mut fake = files();
        fake.archive_out = "f\n".into();
        let lab = lab(Exec::Tmsh { bash: true }, fake).await;
        let (_, on) = collect();
        lab.ws.extract(&lab.node, "/w/a.zip", "/w", "out", ArchiveKind::Zip, on).await.unwrap();
    }

    #[tokio::test]
    async fn an_extract_that_fails_says_why_and_a_name_that_is_not_one_is_refused_at_once() {
        let mut fake = files();
        fake.archive_out = "mkdir: cannot create directory '/w/out': File exists\n".into();
        fake.archive_status = 1;
        let lab = lab(Exec::Bash, fake).await;
        let (_, on) = collect();
        let error = lab.ws.extract(&lab.node, "/w/a.zip", "/w", "out", ArchiveKind::Zip, on).await.unwrap_err().to_string();
        assert_eq!(error, "mkdir: cannot create directory '/w/out': File exists");
        let before = lab.server.commands().len();
        let (_, on) = collect();
        assert!(lab.ws.extract(&lab.node, "/w/a.zip", "/w", "a/b", ArchiveKind::Zip, on).await.is_err());
        let (_, on) = collect();
        assert!(lab.ws.compress(&lab.node, "/w", &names(&["a"]), "", ArchiveFormat::Zip, on).await.is_err());
        assert_eq!(lab.server.commands().len(), before);
        assert_eq!(lab.ws.archive_jobs(), 0);
    }
}
