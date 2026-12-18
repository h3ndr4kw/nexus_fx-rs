//! An in-process SSH server on 127.0.0.1 for the connection tests. It
//! records what the client does so tests can assert on the wire facts.
#![allow(dead_code)]

use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::{HashAlg, PrivateKey, PublicKey};
use russh::server::{self, Auth, Msg, Response, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, MethodKind, MethodSet, Pty};
use tokio::net::TcpListener;

pub const HOST_KEY_1: &str = include_str!("host1");
pub const HOST_KEY_2: &str = include_str!("host2");
pub const CLIENT_KEY: &str = include_str!("client");

pub fn private_key(pem: &str) -> PrivateKey {
    // A Windows checkout may have turned the key files' line ends into CRLF.
    PrivateKey::from_openssh(pem.replace("\r\n", "\n")).expect("test key parses")
}

pub fn fingerprint_of(key: &PrivateKey) -> String {
    key.public_key().fingerprint(HashAlg::Sha256).to_string()
}

#[derive(Clone)]
pub struct ServerOptions {
    pub password: Option<String>,
    pub public_key: Option<PublicKey>,
    /// Keyboard-interactive: the password and how many prompts to ask.
    pub keyboard_interactive: Option<(String, usize)>,
    pub host_key: &'static str,
    pub kex: Option<Vec<russh::kex::Name>>,
    /// The server's receive window. A small one keeps the client's writes in
    /// flight bounded; russh peers that both block in a socket write while
    /// neither reads can otherwise stall each other at the TCP level (real
    /// servers do not, they use non-blocking I/O).
    pub window_size: Option<u32>,
    /// The largest packet the client may send; small packets make the server
    /// echo many small messages.
    pub packet_size: Option<u32>,
    /// Delay before the PTY request is answered (to open a window in which
    /// the client has read its size but is not yet connected).
    pub pty_delay: Option<Duration>,
    /// How a command run without a shell is answered.
    pub exec: Exec,
    /// Whether the `sftp` subsystem is there.
    pub sftp: bool,
    /// The folders SFTP and `ls` show.
    pub files: Arc<Mutex<FakeFiles>>,
    /// How long a password waits for its answer.
    pub auth_delay: Option<Duration>,
}

/// The answer to a command run without a shell.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Exec {
    /// A shell that runs it: the probe echo and `ls -la '<dir>'`.
    #[default]
    Bash,
    /// An F5: everything is a `Syntax Error:` but `run util bash -c "..."`,
    /// and that too when `bash` is false.
    Tmsh { bash: bool },
    /// The request is refused.
    Refused,
}

#[derive(Clone)]
pub struct FakeFile {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: u32,
    /// What a symbolic link points at.
    pub link: Option<String>,
}

impl FakeFile {
    pub fn file(name: &str, size: u64, mtime: u32) -> FakeFile {
        FakeFile { name: name.into(), is_dir: false, size, mtime, link: None }
    }
    pub fn dir(name: &str, mtime: u32) -> FakeFile {
        FakeFile { name: name.into(), is_dir: true, size: 4096, mtime, link: None }
    }
    pub fn link(name: &str, target: &str) -> FakeFile {
        FakeFile { name: name.into(), is_dir: false, size: target.len() as u64, mtime: 0, link: Some(target.into()) }
    }
}

/// The folders of the server. A folder that is not in `dirs` is not there.
#[derive(Clone, Default)]
pub struct FakeFiles {
    pub dirs: std::collections::BTreeMap<String, Vec<FakeFile>>,
    /// Folders SFTP refuses (the shell still lists them).
    pub sftp_denied: Vec<String>,
    /// Folders nobody may read.
    pub denied: Vec<String>,
    /// Folders whose listing never comes.
    pub hang: Vec<String>,
    /// Folders in which nothing may be made, renamed or removed.
    pub read_only: Vec<String>,
    /// The shell does not say how a command that changes things ended.
    pub mute: bool,
    /// What files hold, by path. A file without an entry holds zeros.
    pub contents: std::collections::BTreeMap<String, Vec<u8>>,
    /// tmsh does not pass what is sent to a command on to bash.
    pub deaf_stdin: bool,
    /// A file that is read ends after this many bytes.
    pub cut_reads_at: Option<usize>,
    /// What the node says to the probe before a compress.
    pub archive_stats: String,
    /// What a compress or extract prints, and the status it ends with.
    pub archive_out: String,
    pub archive_status: u32,
    /// The archive command ends without saying its status (a lost connection).
    pub archive_cut: bool,
}

impl FakeFiles {
    pub fn with(mut self, dir: &str, files: Vec<FakeFile>) -> FakeFiles {
        self.dirs.insert(dir.to_string(), files);
        self
    }

    pub fn with_file(mut self, path: &str, bytes: &[u8]) -> FakeFiles {
        self.put(path, bytes.to_vec()).expect("a folder for the file");
        self
    }

    /// The file at `path` with these bytes; made when it is not there.
    pub fn put(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), &'static str> {
        if let Some(why) = self.locked(path) {
            return Err(why);
        }
        if self.dirs.contains_key(path) {
            return Err("Is a directory");
        }
        let (parent, name) = Self::split(path);
        let list = self.dirs.get_mut(&parent).ok_or("No such file or directory")?;
        match list.iter_mut().find(|f| f.name == name) {
            Some(f) => f.size = bytes.len() as u64,
            None => list.push(FakeFile::file(&name, bytes.len() as u64, 0)),
        }
        self.contents.insert(path.to_string(), bytes);
        Ok(())
    }

    /// What a link at `path` leads to, or `path`.
    pub fn real(&self, path: &str) -> String {
        self.find(path).and_then(|f| f.link.clone()).unwrap_or_else(|| path.to_string())
    }

    pub fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains_key(&self.real(path))
    }

    /// The bytes of the file at `path`, as a reader gets them.
    pub fn read(&self, path: &str) -> Result<Vec<u8>, &'static str> {
        let path = self.real(path);
        if self.dirs.contains_key(&path) {
            return Err("Is a directory");
        }
        let file = self.find(&path).ok_or("No such file or directory")?;
        if self.denied.contains(&Self::split(&path).0) {
            return Err("Permission denied");
        }
        let mut bytes = self.contents.get(&path).cloned().unwrap_or_else(|| vec![0u8; file.size as usize]);
        if let Some(cut) = self.cut_reads_at {
            bytes.truncate(cut);
        }
        Ok(bytes)
    }

    /// The bytes of every file at or below `path`.
    pub fn tree_size(&self, path: &str) -> u64 {
        if !self.dirs.contains_key(path) {
            return self.find(path).map(|f| f.size).unwrap_or(0);
        }
        let under = format!("{path}/");
        self.dirs
            .iter()
            .filter(|(dir, _)| *dir == path || dir.starts_with(&under))
            .flat_map(|(_, list)| list.iter().filter(|f| !f.is_dir).map(|f| f.size))
            .sum()
    }

    /// `cp -RP`: `from` and all below it once more, at `to`.
    pub fn copy(&mut self, from: &str, to: &str) -> Result<(), &'static str> {
        if let Some(why) = self.locked(to) {
            return Err(why);
        }
        if self.exists(to) {
            return Err("File exists");
        }
        let Some(mut entry) = self.find(from).cloned() else { return Err("No such file or directory") };
        let (to_parent, to_name) = Self::split(to);
        entry.name = to_name;
        self.dirs.get_mut(&to_parent).ok_or("No such file or directory")?.push(entry);
        let under = format!("{from}/");
        let below = |path: &String| *path == from || path.starts_with(&under);
        let dirs: Vec<(String, Vec<FakeFile>)> = self.dirs.iter().filter(|(d, _)| below(d)).map(|(d, l)| (d.clone(), l.clone())).collect();
        for (dir, list) in dirs {
            self.dirs.insert(format!("{to}{}", &dir[from.len()..]), list);
        }
        let contents: Vec<(String, Vec<u8>)> = self.contents.iter().filter(|(p, _)| below(p)).map(|(p, b)| (p.clone(), b.clone())).collect();
        for (path, bytes) in contents {
            self.contents.insert(format!("{to}{}", &path[from.len()..]), bytes);
        }
        Ok(())
    }

    /// Every path there is, for a test to look for what should not be.
    pub fn paths(&self) -> Vec<String> {
        self.dirs
            .iter()
            .flat_map(|(dir, list)| list.iter().map(move |f| if dir == "/" { format!("/{}", f.name) } else { format!("{dir}/{}", f.name) }))
            .collect()
    }

    /// The folder `path` is in and its name there.
    fn split(path: &str) -> (String, String) {
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        (if parent.is_empty() { "/".to_string() } else { parent.to_string() }, name.to_string())
    }

    pub fn find(&self, path: &str) -> Option<&FakeFile> {
        let (parent, name) = Self::split(path);
        self.dirs.get(&parent)?.iter().find(|f| f.name == name)
    }

    pub fn exists(&self, path: &str) -> bool {
        self.dirs.contains_key(path) || self.find(path).is_some()
    }

    /// Why nothing in the folder of `path` may change.
    fn locked(&self, path: &str) -> Option<&'static str> {
        let (parent, _) = Self::split(path);
        self.read_only.contains(&parent).then_some("Permission denied")
    }

    pub fn add(&mut self, path: &str, is_dir: bool) -> Result<(), &'static str> {
        if let Some(why) = self.locked(path) {
            return Err(why);
        }
        if self.exists(path) {
            return Err("File exists");
        }
        let (parent, name) = Self::split(path);
        let Some(list) = self.dirs.get_mut(&parent) else { return Err("No such file or directory") };
        list.push(if is_dir { FakeFile::dir(&name, 0) } else { FakeFile::file(&name, 0, 0) });
        if is_dir {
            self.dirs.insert(path.to_string(), Vec::new());
        }
        Ok(())
    }

    /// Takes the entry at `path` away, with all under it.
    pub fn remove(&mut self, path: &str) -> Result<(), &'static str> {
        if let Some(why) = self.locked(path) {
            return Err(why);
        }
        if !self.exists(path) {
            return Err("No such file or directory");
        }
        let (parent, name) = Self::split(path);
        if let Some(list) = self.dirs.get_mut(&parent) {
            list.retain(|f| f.name != name);
        }
        let under = format!("{path}/");
        self.dirs.retain(|dir, _| dir != path && !dir.starts_with(&under));
        self.contents.retain(|file, _| file != path && !file.starts_with(&under));
        Ok(())
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), &'static str> {
        if let Some(why) = self.locked(from).or_else(|| self.locked(to)) {
            return Err(why);
        }
        let Some(mut entry) = self.find(from).cloned() else { return Err("No such file or directory") };
        let (from_parent, from_name) = Self::split(from);
        let (to_parent, to_name) = Self::split(to);
        self.dirs.get_mut(&from_parent).expect("found above").retain(|f| f.name != from_name);
        entry.name = to_name;
        self.dirs.get_mut(&to_parent).ok_or("No such file or directory")?.push(entry);
        let under = format!("{from}/");
        let moved: Vec<String> = self.dirs.keys().filter(|d| *d == from || d.starts_with(&under)).cloned().collect();
        for dir in moved {
            let list = self.dirs.remove(&dir).expect("listed above");
            self.dirs.insert(format!("{to}{}", &dir[from.len()..]), list);
        }
        let held: Vec<String> = self.contents.keys().filter(|p| *p == from || p.starts_with(&under)).cloned().collect();
        for path in held {
            let bytes = self.contents.remove(&path).expect("listed above");
            self.contents.insert(format!("{to}{}", &path[from.len()..]), bytes);
        }
        Ok(())
    }
}

impl Default for ServerOptions {
    fn default() -> Self {
        ServerOptions {
            password: None,
            public_key: None,
            keyboard_interactive: None,
            host_key: HOST_KEY_1,
            kex: None,
            window_size: None,
            packet_size: None,
            pty_delay: None,
            exec: Exec::Bash,
            sftp: false,
            files: Arc::default(),
            auth_delay: None,
        }
    }
}

impl ServerOptions {
    pub fn password(pw: &str) -> Self {
        ServerOptions { password: Some(pw.into()), ..Default::default() }
    }
}

type Shell = Option<(server::Handle, ChannelId)>;

#[derive(Default)]
pub struct Recorded {
    /// One entry per authentication attempt, e.g. `password:root`.
    pub auth_attempts: Mutex<Vec<String>>,
    /// Users that authenticated successfully.
    pub logins: Mutex<Vec<String>>,
    pub window_changes: Arc<Mutex<Vec<(u32, u32)>>>,
    pub pty_requests: Arc<Mutex<Vec<(String, u32, u32)>>>,
    /// Connections that have ended (handler dropped).
    pub connections_ended: std::sync::atomic::AtomicUsize,
    /// `host:port` of every direct-tcpip request.
    pub forwards: Mutex<Vec<String>>,
    /// Answers to keyboard-interactive prompts.
    pub kbd_answers: Mutex<Vec<Vec<String>>>,
    /// Bytes the client sent to the shell.
    pub received: Mutex<Vec<u8>>,
    pub channel_closed: Mutex<bool>,
    pub shell: Mutex<Shell>,
    /// Every command run without a shell, in order.
    pub commands: Mutex<Vec<String>>,
    /// How many times SFTP was started.
    pub sftp_started: std::sync::atomic::AtomicUsize,
}

pub struct TestServer {
    pub port: u16,
    pub fingerprint: String,
    pub window_changes: Arc<Mutex<Vec<(u32, u32)>>>,
    pub pty_requests: Arc<Mutex<Vec<(String, u32, u32)>>>,
    pub recorded: Arc<Recorded>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TestServer {
    pub async fn start(options: ServerOptions) -> TestServer {
        let key = private_key(options.host_key);
        let fingerprint = fingerprint_of(&key);
        let mut methods = Vec::new();
        if options.password.is_some() {
            methods.push(MethodKind::Password);
        }
        if options.public_key.is_some() {
            methods.push(MethodKind::PublicKey);
        }
        if options.keyboard_interactive.is_some() {
            methods.push(MethodKind::KeyboardInteractive);
        }
        let mut preferred = russh::Preferred::default();
        if let Some(kex) = &options.kex {
            let mut v = kex.clone();
            v.push(russh::kex::EXTENSION_SUPPORT_AS_SERVER);
            v.push(russh::kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER);
            preferred.kex = Cow::Owned(v);
        }
        let config = Arc::new(server::Config {
            methods: MethodSet::from(&methods[..]),
            keys: vec![key],
            auth_rejection_time: Duration::from_millis(5),
            auth_rejection_time_initial: Some(Duration::ZERO),
            inactivity_timeout: Some(Duration::from_secs(60)),
            preferred,
            window_size: options.window_size.unwrap_or(server::Config::default().window_size),
            maximum_packet_size: options
                .packet_size
                .unwrap_or(server::Config::default().maximum_packet_size),
            ..Default::default()
        });
        let recorded = Arc::new(Recorded::default());
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().unwrap().port();
        let mut factory = Factory { options, recorded: recorded.clone() };
        let task = tokio::spawn(async move {
            let _ = factory.run_on_socket(config, &listener).await;
        });
        TestServer {
            port,
            fingerprint,
            window_changes: recorded.window_changes.clone(),
            pty_requests: recorded.pty_requests.clone(),
            recorded,
            task,
        }
    }

    pub fn auth_attempts(&self) -> Vec<String> {
        self.recorded.auth_attempts.lock().unwrap().clone()
    }

    pub fn logins(&self) -> Vec<String> {
        self.recorded.logins.lock().unwrap().clone()
    }

    pub fn connections_ended(&self) -> usize {
        self.recorded.connections_ended.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn forwards(&self) -> Vec<String> {
        self.recorded.forwards.lock().unwrap().clone()
    }

    pub fn commands(&self) -> Vec<String> {
        self.recorded.commands.lock().unwrap().clone()
    }

    pub fn sftp_started(&self) -> usize {
        self.recorded.sftp_started.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn received(&self) -> Vec<u8> {
        self.recorded.received.lock().unwrap().clone()
    }

    pub fn channel_closed(&self) -> bool {
        *self.recorded.channel_closed.lock().unwrap()
    }

    /// Closes the shell channel from the server side.
    pub async fn close_channel(&self) {
        let shell = self.recorded.shell.lock().unwrap().as_ref().map(|(h, c)| (h.clone(), *c));
        if let Some((handle, id)) = shell {
            let _ = handle.eof(id).await;
            let _ = handle.close(id).await;
        }
    }

    /// Ends the shell like a program that exited with `code`: EOF first,
    /// then the exit status, then the close (the order OpenSSH uses).
    pub async fn exit_shell(&self, code: u32) {
        let shell = self.recorded.shell.lock().unwrap().as_ref().map(|(h, c)| (h.clone(), *c));
        if let Some((handle, id)) = shell {
            let _ = handle.eof(id).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            let _ = handle.exit_status_request(id, code).await;
            let _ = handle.close(id).await;
        }
    }

    /// The exit status alone: the channel stays open, as when a background
    /// job still holds the terminal.
    pub async fn exit_but_stay_open(&self, code: u32) {
        let shell = self.recorded.shell.lock().unwrap().as_ref().map(|(h, c)| (h.clone(), *c));
        if let Some((handle, id)) = shell {
            let _ = handle.exit_status_request(id, code).await;
        }
    }

    /// Ends the shell like a program killed by `SIGKILL`.
    pub async fn kill_shell(&self) {
        let shell = self.recorded.shell.lock().unwrap().as_ref().map(|(h, c)| (h.clone(), *c));
        if let Some((handle, id)) = shell {
            let _ = handle.exit_signal_request(id, russh::Sig::KILL, false, String::new(), String::new()).await;
            let _ = handle.close(id).await;
        }
    }
}

/// A TCP pass-through to the server that can be cut, as a lost network.
pub struct Relay {
    pub port: u16,
    cut: tokio::sync::watch::Sender<bool>,
}

impl Relay {
    pub async fn to(server: u16) -> Relay {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().unwrap().port();
        let (cut, watching) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            // Every connection is passed on, so a restart reaches the server
            // again once the relay is healed.
            while let Ok((mut client, _)) = listener.accept().await {
                let mut watching = watching.clone();
                tokio::spawn(async move {
                    let Ok(mut upstream) = tokio::net::TcpStream::connect(("127.0.0.1", server)).await else { return };
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut client, &mut upstream) => {}
                        _ = watching.wait_for(|cut| *cut) => {}
                    }
                });
            }
        });
        Relay { port, cut }
    }

    /// Drops both sockets.
    pub fn cut(&self) {
        let _ = self.cut.send(true);
    }

    /// Lets new connections through again.
    pub fn heal(&self) {
        let _ = self.cut.send(false);
    }
}

struct Factory {
    options: ServerOptions,
    recorded: Arc<Recorded>,
}

impl server::Server for Factory {
    type Handler = Conn;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Conn {
        Conn { options: self.options.clone(), recorded: self.recorded.clone(),
            user: String::new(),
            forwarded: Default::default(),
            fresh: Default::default(),
            taking: Default::default(),
        }
    }
}

struct Conn {
    options: ServerOptions,
    recorded: Arc<Recorded>,
    user: String,
    /// direct-tcpip channels: their bytes belong to the forwarded stream.
    forwarded: std::collections::HashSet<ChannelId>,
    /// Session channels nothing was asked of yet. SFTP needs the channel
    /// itself; a shell or a command lets it go, as before.
    fresh: std::collections::HashMap<ChannelId, Channel<Msg>>,
    /// Commands that are sent bytes, and what came so far.
    taking: std::collections::HashMap<ChannelId, (Taking, Vec<u8>)>,
}

/// What a command does with the bytes it is sent.
enum Taking {
    /// `cat > path`
    File(String),
    /// `cat | wc -c`
    Count,
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.recorded.connections_ended.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Conn {
    fn tmsh(&self) -> bool {
        matches!(self.options.exec, Exec::Tmsh { .. })
    }

    /// The end of a command: what it said, its status, and the close.
    fn end(&self, channel: ChannelId, out: Vec<u8>, err: String, status: u32, session: &mut Session) -> Result<(), russh::Error> {
        if !out.is_empty() {
            session.data(channel, out)?;
        }
        if !err.is_empty() {
            // tmsh prints bash's errors among its output.
            if self.tmsh() {
                session.data(channel, err.into_bytes())?;
            } else {
                session.extended_data(channel, 1, err.into_bytes())?;
            }
        }
        session.exit_status_request(channel, if self.tmsh() { 0 } else { status })?;
        session.eof(channel)?;
        session.close(channel)
    }

    /// The input of a command has ended.
    fn taken(&self, channel: ChannelId, taking: Taking, bytes: Vec<u8>, session: &mut Session) -> Result<(), russh::Error> {
        match taking {
            Taking::Count => self.end(channel, format!("{}\n", bytes.len()).into_bytes(), String::new(), 0, session),
            Taking::File(path) => match self.options.files.lock().unwrap().put(&path, bytes) {
                Ok(()) => self.end(channel, Vec::new(), String::new(), 0, session),
                Err(why) => self.end(channel, Vec::new(), format!("bash: {path}: {why}\n"), 1, session),
            },
        }
    }

    fn attempt(&self, what: &str, user: &str) {
        self.recorded.auth_attempts.lock().unwrap().push(format!("{what}:{user}"));
    }
}

impl server::Handler for Conn {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.attempt("password", user);
        self.user = user.to_string();
        if let Some(delay) = self.options.auth_delay {
            tokio::time::sleep(delay).await;
        }
        if self.options.password.as_deref() == Some(password) {
            Ok(Auth::Accept)
        } else {
            Ok(Auth::reject())
        }
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        self.attempt("publickey", user);
        self.user = user.to_string();
        let accepted = self
            .options
            .public_key
            .as_ref()
            .is_some_and(|k| k.key_data() == key.public_key.key_data());
        Ok(if accepted { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        self.attempt("keyboard-interactive", user);
        self.user = user.to_string();
        let Some((password, prompts)) = self.options.keyboard_interactive.clone() else {
            return Ok(Auth::reject());
        };
        match response {
            None => Ok(Auth::Partial {
                name: Cow::Borrowed(""),
                instructions: Cow::Borrowed(""),
                prompts: Cow::Owned(vec![(Cow::Borrowed("Password: "), false); prompts]),
            }),
            Some(r) => {
                let answers: Vec<String> =
                    r.map(|b| String::from_utf8_lossy(&b).into_owned()).collect();
                let ok = answers.len() == prompts && answers.iter().all(|a| *a == password);
                self.recorded.kbd_answers.lock().unwrap().push(answers);
                Ok(if ok { Auth::Accept } else { Auth::reject() })
            }
        }
    }

    async fn auth_succeeded(&mut self, _session: &mut Session) -> Result<(), Self::Error> {
        self.recorded.logins.lock().unwrap().push(self.user.clone());
        Ok(())
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        *self.recorded.shell.lock().unwrap() = Some((session.handle(), channel.id()));
        self.fresh.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _originator: &str,
        _originator_port: u32,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.recorded.forwards.lock().unwrap().push(format!("{host}:{port}"));
        let upstream = tokio::net::TcpStream::connect((host, port as u16)).await;
        match upstream {
            Ok(mut upstream) => {
                self.forwarded.insert(channel.id());
                reply.accept().await;
                tokio::spawn(async move {
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream).await;
                });
            }
            Err(_) => reply.reject(russh::ChannelOpenFailure::ConnectFailed).await,
        }
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        term: &str,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.fresh.remove(&channel);
        self.recorded.pty_requests.lock().unwrap().push((term.to_string(), col_width, row_height));
        if let Some(delay) = self.options.pty_delay {
            tokio::time::sleep(delay).await;
        }
        session.channel_success(channel)
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.fresh.remove(&channel);
        let command = String::from_utf8_lossy(data).into_owned();
        self.recorded.commands.lock().unwrap().push(command.clone());
        if self.options.exec == Exec::Refused {
            return session.channel_failure(channel);
        }
        session.channel_success(channel)?;
        if let Some((script, kept_input)) = script_of(&self.options, &command) {
            if let Some(quoted) = script.strip_prefix("cat -- ") {
                let path = words(quoted).remove(0);
                let read = self.options.files.lock().unwrap().read(&path);
                return match read {
                    Ok(bytes) => self.end(channel, bytes, String::new(), 0, session),
                    Err(why) => self.end(channel, Vec::new(), format!("cat: {path}: {why}\n"), 1, session),
                };
            }
            // Through tmsh the channel's input is descriptor 3, where it
            // was kept; a plain shell hands it to the command.
            let fed = if self.tmsh() { script.strip_prefix("cat <&3 ").filter(|_| kept_input) } else { script.strip_prefix("cat ") };
            let taking = match fed {
                Some("| wc -c") => Some(Taking::Count),
                Some(rest) => rest.strip_prefix("> ").map(|quoted| Taking::File(words(quoted).remove(0))),
                None => None,
            };
            if let Some(taking) = taking {
                if self.tmsh() && self.options.files.lock().unwrap().deaf_stdin {
                    return self.taken(channel, taking, Vec::new(), session);
                }
                self.taking.insert(channel, (taking, Vec::new()));
                return Ok(());
            }
        }
        // A folder that hangs: the command is taken and never answered.
        let Some((out, err, status)) = answer(&self.options, &command) else { return Ok(()) };
        if !out.is_empty() {
            session.data(channel, out.into_bytes())?;
        }
        if !err.is_empty() {
            session.extended_data(channel, 1, err.into_bytes())?;
        }
        session.exit_status_request(channel, status)?;
        session.eof(channel)?;
        session.close(channel)
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let Some(stream) = self.fresh.remove(&channel) else {
            return session.channel_failure(channel);
        };
        if name != "sftp" || !self.options.sftp {
            return session.channel_failure(channel);
        }
        session.channel_success(channel)?;
        // Its bytes are SFTP's: not the shell's to echo.
        self.forwarded.insert(channel);
        self.recorded.sftp_started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let sftp = Sftp { files: self.options.files.clone(), open: Default::default(), reading: Default::default(), next: 0 };
        russh_sftp::server::run(stream.into_stream(), sftp).await;
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.fresh.remove(&channel);
        session.channel_success(channel)?;
        session.data(channel, b"READY\r\n".to_vec())
    }

    async fn window_change_request(
        &mut self,
        _channel: ChannelId,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.recorded.window_changes.lock().unwrap().push((col_width, row_height));
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.forwarded.contains(&channel) {
            return Ok(());
        }
        if let Some((_, bytes)) = self.taking.get_mut(&channel) {
            bytes.extend_from_slice(data);
            return Ok(());
        }
        self.recorded.received.lock().unwrap().extend_from_slice(data);
        session.data(channel, data.to_vec())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        match self.taking.remove(&channel) {
            Some((taking, bytes)) => self.taken(channel, taking, bytes, session),
            None => Ok(()),
        }
    }

    async fn channel_close(
        &mut self,
        _channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        *self.recorded.channel_closed.lock().unwrap() = true;
        Ok(())
    }
}

/// The bash script in `command`, and whether the channel's input was
/// kept for it as descriptor 3. `None` when no bash runs it.
fn script_of(options: &ServerOptions, command: &str) -> Option<(String, bool)> {
    use base64::Engine;
    match options.exec {
        Exec::Bash => Some((command.to_string(), false)),
        Exec::Refused | Exec::Tmsh { bash: false } => None,
        Exec::Tmsh { bash: true } => {
            let inner = command.strip_prefix("run util bash -c \"").and_then(|c| c.strip_suffix('"'))?;
            let (inner, kept) = match inner.strip_prefix("exec 3<&0; ") {
                Some(rest) => (rest, true),
                None => (inner, false),
            };
            let encoded = inner.strip_prefix("echo ").and_then(|c| c.strip_suffix(" | base64 -d | bash"))?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
            Some((String::from_utf8(bytes).ok()?, kept))
        }
    }
}

/// What a command prints (stdout, stderr) and its status; `None` when it
/// never answers.
fn answer(options: &ServerOptions, command: &str) -> Option<(String, String, u32)> {
    match options.exec {
        Exec::Bash | Exec::Refused => bash(&options.files, command),
        Exec::Tmsh { bash: allowed } => {
            let inner = command.strip_prefix("run util bash -c \"").and_then(|c| c.strip_suffix('"'));
            let Some(inner) = inner else {
                let word = command.split_whitespace().next().unwrap_or("");
                return Some((format!("Syntax Error: unexpected argument \"{word}\"\n"), String::new(), 0));
            };
            if !allowed {
                return Some(("Syntax Error: \"bash\" is not available to this user\n".to_string(), String::new(), 0));
            }
            match inner.strip_prefix("echo ").and_then(|c| c.strip_suffix(" | base64 -d | bash")) {
                Some(encoded) => {
                    use base64::Engine;
                    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).expect("base64 from the client");
                    bash(&options.files, &String::from_utf8(bytes).expect("utf-8 from the client"))
                }
                None => bash(&options.files, inner),
            }
        }
    }
}

/// The quoted words of `text`, as a shell reads `'a' 'b'\''c'`.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => (quoted, started) = (!quoted, true),
            '\\' if !quoted => {
                word.extend(chars.next());
                started = true;
            }
            ' ' if !quoted => {
                if std::mem::take(&mut started) {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// The commands that change the folders: what each says and its status.
fn change(files: &mut FakeFiles, command: &str) -> (String, u32) {
    let said = |name: &str, path: &str, result: Result<(), &str>| match result {
        Ok(()) => (String::new(), 0),
        Err(why) => (format!("{name}: cannot change '{path}': {why}\n"), 1),
    };
    if let Some(rest) = command.strip_prefix("if test -L ") {
        let path = words(rest).remove(0).trim_end_matches(';').to_string();
        let mut out = String::new();
        if files.find(&path).is_some_and(|f| f.link.is_some()) {
            out.push_str("L\n");
        }
        if files.is_dir(&path) {
            out.push_str("D\n");
        } else if files.find(&files.real(&path)).is_some() {
            match files.read(&path) {
                Ok(_) => out.push_str(&format!("{}\n", files.find(&files.real(&path)).map(|f| f.size).unwrap_or(0))),
                Err(why) => return (format!("bash: {path}: {why}\n"), 1),
            }
        } else if files.find(&path).is_none() {
            out.push_str("G\n");
        }
        return (out, 0);
    }
    if let Some(rest) = command.strip_prefix("du -sb -- ") {
        let path = &words(rest)[0];
        if !files.exists(path) {
            return (format!("du: cannot access '{path}': No such file or directory\n"), 1);
        }
        return (format!("{}\t{path}\n", files.tree_size(path)), 0);
    }
    if let Some(rest) = command.strip_prefix("mkdir -p -- ") {
        let path = &words(rest)[0];
        if files.dirs.contains_key(path) {
            return (String::new(), 0);
        }
        return said("mkdir", path, files.add(path, true));
    }
    if let Some(rest) = command.strip_prefix("mv -f -- ") {
        let paths = words(rest);
        if files.find(&paths[1]).is_some()
            && !files.dirs.contains_key(&paths[1])
            && let Err(why) = files.remove(&paths[1])
        {
            return said("mv", &paths[1], Err(why));
        }
        return said("mv", &paths[0], files.rename(&paths[0], &paths[1]));
    }
    if let Some(rest) = command.strip_prefix("cp -RP -- ") {
        let paths = words(rest);
        return said("cp", &paths[0], files.copy(&paths[0], &paths[1]));
    }
    if let Some(rest) = command.strip_prefix("echo ")
        && let Some((encoded, to)) = rest.split_once(" | base64 -d ")
    {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).expect("base64 from the client");
        let (append, quoted) = match to.strip_prefix(">> ") {
            Some(quoted) => (true, quoted),
            None => (false, to.strip_prefix("> ").expect("a redirection")),
        };
        let path = words(quoted).remove(0);
        let mut all = if append { files.contents.get(&path).cloned().unwrap_or_default() } else { Vec::new() };
        all.extend_from_slice(&bytes);
        return said("bash", &path, files.put(&path, all));
    }
    // `cat -- 'part' > 'file'`: the file takes the bytes of the part.
    if let Some(rest) = command.strip_prefix("cat -- ")
        && let Some((from, to)) = rest.split_once(" > ")
    {
        let (from, to) = (words(from).remove(0), words(to).remove(0));
        return match files.read(&from) {
            Ok(bytes) => said("bash", &to, files.put(&to, bytes)),
            Err(why) => (format!("cat: {from}: {why}\n"), 1),
        };
    }
    // `{ cat -- 'a' && echo && cat -- 'b'; } > 'part'`: the files joined.
    if let Some(rest) = command.strip_prefix("{ cat -- ")
        && let Some((chain, to)) = rest.split_once("; } > ")
    {
        let to = words(to).remove(0);
        let mut joined = Vec::new();
        for (at, piece) in chain.split(" && echo && cat -- ").enumerate() {
            let path = words(piece).remove(0);
            match files.read(&path) {
                Ok(bytes) => {
                    if at > 0 {
                        joined.push(b'\n');
                    }
                    joined.extend(bytes);
                }
                Err(why) => return (format!("cat: {path}: {why}\n"), 1),
            }
        }
        return said("bash", &to, files.put(&to, joined));
    }
    // `test ! -e T && test ! -L T && mv -- P T`: moved only to a free name.
    if let Some(rest) = command.strip_prefix("test ! -e ")
        && let Some((to, tail)) = rest.split_once(" && test ! -L ")
        && let Some((_, moves)) = tail.split_once(" && mv -- ")
    {
        let to = words(to).remove(0);
        if files.exists(&to) {
            return (String::new(), 1);
        }
        let paths = words(moves);
        return said("mv", &paths[0], files.rename(&paths[0], &paths[1]));
    }
    if let Some(rest) = command.strip_prefix("test -e ") {
        let path = &words(rest)[0];
        return (String::new(), if files.exists(path) { 0 } else { 1 });
    }
    if let Some(rest) = command.strip_prefix("set -C; : > ") {
        let path = &words(rest)[0];
        return said("bash", path, files.add(path, false));
    }
    if let Some(rest) = command.strip_prefix("mkdir -- ") {
        let path = &words(rest)[0];
        return said("mkdir", path, files.add(path, true));
    }
    if let Some(rest) = command.strip_prefix("mv -- ") {
        let paths = words(rest);
        return said("mv", &paths[0], files.rename(&paths[0], &paths[1]));
    }
    for (prefix, folders) in [("rm -r -- ", true), ("rm -- ", false)] {
        if let Some(rest) = command.strip_prefix(prefix) {
            let path = &words(rest)[0];
            if !folders && files.dirs.contains_key(path) {
                return said("rm", path, Err("Is a directory"));
            }
            return said("rm", path, files.remove(path));
        }
    }
    (format!("bash: {command}: command not found\n"), 127)
}

fn bash(files: &Mutex<FakeFiles>, command: &str) -> Option<(String, String, u32)> {
    // A compress or extract: a subshell that ends by saying its status. The
    // fake does not run it; it says what it was told to say.
    if let Some(rest) = command.strip_prefix("( ")
        && let Some((inner, tail)) = rest.rsplit_once(" ) 2>&1; rc=$?; echo; echo \"")
        && let Some(marker) = tail.strip_suffix("$rc\"")
    {
        let files = files.lock().unwrap();
        let probe = inner.contains("echo \"entries ");
        let (out, status) = if probe { (files.archive_stats.clone(), 0) } else { (files.archive_out.clone(), files.archive_status) };
        let end = if files.archive_cut && !probe { String::new() } else { format!("\n{marker}{status}\n") };
        return Some((format!("{out}{end}"), String::new(), 0));
    }
    if let Some(inner) = command.strip_prefix("{ ").and_then(|c| c.strip_suffix("; } 2>&1; echo \"__NEXUS_RC__$?\"")) {
        let mut files = files.lock().unwrap();
        let (out, status) = change(&mut files, inner);
        let end = if files.mute { String::new() } else { format!("__NEXUS_RC__{status}\n") };
        // The status of the channel says nothing, as through tmsh.
        return Some((format!("{out}{end}"), String::new(), 0));
    }
    let files = files.lock().unwrap();
    if let Some(text) = command.strip_prefix("echo ") {
        return Some((format!("{text}\n"), String::new(), 0));
    }
    // A GNU node: `ls -b` is there, so the listing is the escaped one.
    let escaped = command
        .strip_prefix("if ls -db / >/dev/null 2>&1; then echo __NEXUS_LSB__; LC_ALL=C TIME_STYLE=locale ls -lab '")
        .and_then(|c| c.split_once("'; else ls -la "))
        .map(|(dir, _)| dir);
    let Some(dir) = escaped else {
        return Some((String::new(), format!("bash: {command}: command not found\n"), 127));
    };
    let dir = dir.replace(r"'\''", "'");
    // The command names the folder with a `/` at its end.
    let dir = if dir.len() > 1 { dir.trim_end_matches('/').to_string() } else { dir };
    if files.hang.contains(&dir) {
        return None;
    }
    if files.denied.contains(&dir) {
        return Some((String::new(), format!("ls: cannot open directory '{dir}': Permission denied\n"), 2));
    }
    let Some(list) = files.dirs.get(&dir) else {
        return Some((String::new(), format!("ls: cannot access '{dir}': No such file or directory\n"), 2));
    };
    let mut out = format!("__NEXUS_LSB__\ntotal {}\n", list.len() * 4);
    let b = |name: &str| name.replace('\\', r"\\").replace(' ', r"\ ").replace('\n', r"\n").replace('\r', r"\r");
    out.push_str("drwxr-xr-x  2 root root 4096 Dec 12 14:30 .\n");
    out.push_str("drwxr-xr-x 20 root root 4096 Dec 12 14:30 ..\n");
    for f in list {
        let (mode, name) = match (&f.link, f.is_dir) {
            (Some(target), _) => ("lrwxrwxrwx", format!("{} -> {}", b(&f.name), b(target))),
            (None, true) => ("drwxr-xr-x", b(&f.name)),
            (None, false) => ("-rw-r--r--", b(&f.name)),
        };
        out.push_str(&format!("{mode}  1 root root {:>6} Dec 12 14:30 {name}\n", f.size));
    }
    Some((out, String::new(), 0))
}

fn ok(id: u32) -> russh_sftp::protocol::Status {
    russh_sftp::protocol::Status {
        id,
        status_code: russh_sftp::protocol::StatusCode::Ok,
        error_message: "Ok".to_string(),
        language_tag: "en-US".to_string(),
    }
}

fn sftp_error(why: &str) -> russh_sftp::protocol::StatusCode {
    use russh_sftp::protocol::StatusCode;
    match why {
        "Permission denied" => StatusCode::PermissionDenied,
        "No such file or directory" => StatusCode::NoSuchFile,
        _ => StatusCode::Failure,
    }
}

/// SFTP over the same folders: opendir, readdir (a hundred names at a
/// time, `.` and `..` first), close, realpath.
struct Sftp {
    files: Arc<Mutex<FakeFiles>>,
    open: std::collections::HashMap<String, (String, usize)>,
    /// Open files, by handle: their paths.
    reading: std::collections::HashMap<String, String>,
    next: usize,
}

fn attrs(f: &FakeFile) -> russh_sftp::protocol::FileAttributes {
    let mut a = russh_sftp::protocol::FileAttributes::empty();
    a.size = Some(f.size);
    a.mtime = Some(f.mtime);
    a.permissions = Some(match (&f.link, f.is_dir) {
        (Some(_), _) => 0o120777,
        (None, true) => 0o040755,
        (None, false) => 0o100644,
    });
    a
}

impl russh_sftp::server::Handler for Sftp {
    type Error = russh_sftp::protocol::StatusCode;

    fn unimplemented(&self) -> Self::Error {
        russh_sftp::protocol::StatusCode::OpUnsupported
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<russh_sftp::protocol::Handle, Self::Error> {
        use russh_sftp::protocol::StatusCode;
        let hangs = self.files.lock().unwrap().hang.contains(&path);
        if hangs {
            std::future::pending::<()>().await;
        }
        {
            let files = self.files.lock().unwrap();
            if files.sftp_denied.contains(&path) || files.denied.contains(&path) {
                return Err(StatusCode::PermissionDenied);
            }
            if !files.dirs.contains_key(&path) {
                return Err(StatusCode::NoSuchFile);
            }
        }
        self.next += 1;
        let handle = format!("h{}", self.next);
        self.open.insert(handle.clone(), (path, 0));
        Ok(russh_sftp::protocol::Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: String) -> Result<russh_sftp::protocol::Name, Self::Error> {
        use russh_sftp::protocol::{File, Name, StatusCode};
        let Some((path, at)) = self.open.get_mut(&handle) else { return Err(StatusCode::Failure) };
        let files_now = self.files.lock().unwrap();
        let list = files_now.dirs.get(path.as_str()).map(Vec::as_slice).unwrap_or_default();
        if *at > list.len() {
            return Err(StatusCode::Eof);
        }
        let mut files = Vec::new();
        if *at == 0 {
            files.push(File::new(".", attrs(&FakeFile::dir(".", 0))));
            files.push(File::new("..", attrs(&FakeFile::dir("..", 0))));
        }
        let end = (*at + 100).min(list.len());
        files.extend(list[*at..end].iter().map(|f| File::new(f.name.clone(), attrs(f))));
        // One past the end says the last names were given.
        *at = if end == list.len() { end + 1 } else { end };
        Ok(Name { id, files })
    }

    async fn close(&mut self, id: u32, handle: String) -> Result<russh_sftp::protocol::Status, Self::Error> {
        self.open.remove(&handle);
        self.reading.remove(&handle);
        Ok(russh_sftp::protocol::Status {
            id,
            status_code: russh_sftp::protocol::StatusCode::Ok,
            error_message: "Ok".to_string(),
            language_tag: "en-US".to_string(),
        })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<russh_sftp::protocol::Attrs, Self::Error> {
        use russh_sftp::protocol::{Attrs, StatusCode};
        let files = self.files.lock().unwrap();
        if let Some(f) = files.find(&path) {
            Ok(Attrs { id, attrs: attrs(f) })
        } else if files.dirs.contains_key(&path) {
            Ok(Attrs { id, attrs: attrs(&FakeFile::dir(&path, 0)) })
        } else {
            Err(StatusCode::NoSuchFile)
        }
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        pflags: russh_sftp::protocol::OpenFlags,
        _attrs: russh_sftp::protocol::FileAttributes,
    ) -> Result<russh_sftp::protocol::Handle, Self::Error> {
        use russh_sftp::protocol::{OpenFlags, StatusCode};
        {
            let mut files = self.files.lock().unwrap();
            let there = files.exists(&filename);
            if pflags.contains(OpenFlags::CREATE) {
                if !there {
                    files.add(&filename, false).map_err(sftp_error)?;
                } else if pflags.contains(OpenFlags::TRUNCATE) {
                    files.put(&filename, Vec::new()).map_err(sftp_error)?;
                } else {
                    return Err(StatusCode::Failure);
                }
            } else if !there {
                return Err(StatusCode::NoSuchFile);
            } else {
                files.read(&filename).map_err(sftp_error)?;
            }
        }
        self.next += 1;
        let handle = format!("h{}", self.next);
        self.reading.insert(handle.clone(), filename);
        Ok(russh_sftp::protocol::Handle { id, handle })
    }

    async fn read(&mut self, id: u32, handle: String, offset: u64, len: u32) -> Result<russh_sftp::protocol::Data, Self::Error> {
        use russh_sftp::protocol::StatusCode;
        let path = self.reading.get(&handle).ok_or(StatusCode::Failure)?;
        let bytes = self.files.lock().unwrap().read(path).map_err(sftp_error)?;
        let from = offset as usize;
        if from >= bytes.len() {
            return Err(StatusCode::Eof);
        }
        let to = (from + len as usize).min(bytes.len());
        Ok(russh_sftp::protocol::Data { id, data: bytes[from..to].to_vec() })
    }

    async fn write(&mut self, id: u32, handle: String, offset: u64, data: Vec<u8>) -> Result<russh_sftp::protocol::Status, Self::Error> {
        use russh_sftp::protocol::StatusCode;
        let path = self.reading.get(&handle).ok_or(StatusCode::Failure)?.clone();
        let mut files = self.files.lock().unwrap();
        let mut bytes = files.contents.get(&path).cloned().unwrap_or_default();
        let from = offset as usize;
        if bytes.len() < from + data.len() {
            bytes.resize(from + data.len(), 0);
        }
        bytes[from..from + data.len()].copy_from_slice(&data);
        files.put(&path, bytes).map_err(sftp_error)?;
        Ok(ok(id))
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<russh_sftp::protocol::Attrs, Self::Error> {
        use russh_sftp::protocol::{Attrs, StatusCode};
        let files = self.files.lock().unwrap();
        let real = files.real(&path);
        if files.dirs.contains_key(&real) {
            Ok(Attrs { id, attrs: attrs(&FakeFile::dir(&real, 0)) })
        } else if let Some(f) = files.find(&real).filter(|f| f.link.is_none()) {
            Ok(Attrs { id, attrs: attrs(f) })
        } else {
            Err(StatusCode::NoSuchFile)
        }
    }

    async fn fstat(&mut self, id: u32, handle: String) -> Result<russh_sftp::protocol::Attrs, Self::Error> {
        let path = self.reading.get(&handle).ok_or(russh_sftp::protocol::StatusCode::Failure)?.clone();
        self.stat(id, path).await
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _attrs: russh_sftp::protocol::FileAttributes,
    ) -> Result<russh_sftp::protocol::Status, Self::Error> {
        self.files.lock().unwrap().add(&path, true).map_err(sftp_error)?;
        Ok(ok(id))
    }

    async fn rename(&mut self, id: u32, oldpath: String, newpath: String) -> Result<russh_sftp::protocol::Status, Self::Error> {
        self.files.lock().unwrap().rename(&oldpath, &newpath).map_err(sftp_error)?;
        Ok(ok(id))
    }

    async fn remove(&mut self, id: u32, filename: String) -> Result<russh_sftp::protocol::Status, Self::Error> {
        let mut files = self.files.lock().unwrap();
        if files.dirs.contains_key(&filename) {
            return Err(russh_sftp::protocol::StatusCode::Failure);
        }
        files.remove(&filename).map_err(sftp_error)?;
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<russh_sftp::protocol::Status, Self::Error> {
        let mut files = self.files.lock().unwrap();
        if files.dirs.get(&path).is_some_and(|list| !list.is_empty()) {
            return Err(russh_sftp::protocol::StatusCode::Failure);
        }
        files.remove(&path).map_err(sftp_error)?;
        Ok(ok(id))
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<russh_sftp::protocol::Name, Self::Error> {
        Ok(russh_sftp::protocol::Name { id, files: vec![russh_sftp::protocol::File::dummy(path)] })
    }
}
