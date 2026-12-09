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
        let (cut, mut watching) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            let (mut client, _) = listener.accept().await.expect("accept");
            let mut upstream = tokio::net::TcpStream::connect(("127.0.0.1", server)).await.expect("connect");
            tokio::select! {
                _ = tokio::io::copy_bidirectional(&mut client, &mut upstream) => {}
                _ = watching.wait_for(|cut| *cut) => {}
            }
        });
        Relay { port, cut }
    }

    /// Drops both sockets.
    pub fn cut(&self) {
        let _ = self.cut.send(true);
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
        }
    }
}

struct Conn {
    options: ServerOptions,
    recorded: Arc<Recorded>,
    user: String,
    /// direct-tcpip channels: their bytes belong to the forwarded stream.
    forwarded: std::collections::HashSet<ChannelId>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.recorded.connections_ended.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Conn {
    fn attempt(&self, what: &str, user: &str) {
        self.recorded.auth_attempts.lock().unwrap().push(format!("{what}:{user}"));
    }
}

impl server::Handler for Conn {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.attempt("password", user);
        self.user = user.to_string();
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
        self.recorded.pty_requests.lock().unwrap().push((term.to_string(), col_width, row_height));
        if let Some(delay) = self.options.pty_delay {
            tokio::time::sleep(delay).await;
        }
        session.channel_success(channel)
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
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
        self.recorded.received.lock().unwrap().extend_from_slice(data);
        session.data(channel, data.to_vec())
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
