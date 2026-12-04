//! Trust-on-first-use store of SSH host keys (`~/.nexus_fx/known_hosts.json`)
//! and the verifier every SSH connection asks before authenticating.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use tokio::sync::{oneshot, watch};

use crate::fsio::write_atomic;

/// Result of comparing a presented host key with what we have on record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyStatus {
    /// The key matches one we trust.
    Trusted,
    /// We have no key of this kind for the host.
    Unknown,
    /// We trust a different key of the same kind for this host.
    Changed,
}

/// What the user chose when asked about a host key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyDecision {
    TrustAlways,
    TrustOnce,
    Reject,
}

/// Everything the trust dialog needs to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKeyPrompt {
    pub host: String,
    pub port: u16,
    pub key_type: String,
    pub fingerprint: String,
    pub status: HostKeyStatus,
    /// For `Changed`: the key we used to trust.
    pub previous_fingerprint: Option<String>,
    /// Human-readable route when the host is reached through a jump host.
    pub via: Option<String>,
    /// Unique per prompt; `Prompter::cancel` names it.
    pub request: u64,
    /// The `SessionId.0` of the tab asking, `None` outside a workspace.
    pub session: Option<u64>,
}

/// Asks the user about an unknown or changed key. A dropped sender counts as
/// `Reject`.
pub trait Prompter: Send + Sync + 'static {
    fn host_key(&self, prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision>;

    /// The prompt `request` is no longer wanted (every tab waiting on it was
    /// closed): dismiss it. Any answer sent afterwards is ignored.
    fn cancel(&self, _request: u64) {}
}

/// A prompter that refuses everything at once.
pub struct RejectAll;

impl Prompter for RejectAll {
    fn host_key(&self, _prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(HostKeyDecision::Reject);
        rx
    }
}

#[derive(Debug, Clone)]
struct Entry {
    host: String,
    port: u16,
    key_type: String,
    fingerprint: String,
    added_at: String,
}

impl Entry {
    fn to_json(&self) -> Value {
        json!({
            "host": self.host,
            "port": self.port,
            "keyType": self.key_type,
            "fingerprint": self.fingerprint,
            "addedAt": self.added_at,
        })
    }

    /// Mirrors Dart `KnownHostEntry.fromJson`: all four fields must have the
    /// right type, `addedAt` falls back to now.
    fn from_json(v: &Value) -> Option<Entry> {
        let o = v.as_object()?;
        let host = o.get("host")?.as_str()?.to_string();
        let port = u16::try_from(o.get("port")?.as_i64()?).ok()?;
        let key_type = o.get("keyType")?.as_str()?.to_string();
        let fingerprint = o.get("fingerprint")?.as_str()?.to_string();
        let added_at = o
            .get("addedAt")
            .and_then(Value::as_str)
            .filter(|s| {
                chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").is_ok()
                    || chrono::DateTime::parse_from_rfc3339(s).is_ok()
            })
            .map(str::to_string)
            .unwrap_or_else(now_iso);
        Some(Entry { host, port, key_type, fingerprint, added_at })
    }
}

/// Like Dart `DateTime.now().toIso8601String()`: local time, no offset,
/// six fractional digits.
fn now_iso() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.6f").to_string()
}

fn norm_host(host: &str) -> String {
    host.trim().to_lowercase()
}

/// Groups key algorithm names that share one key: `ssh-rsa`, `rsa-sha2-256`
/// and `rsa-sha2-512` all sign with the same RSA key, and OpenSSH prompts say
/// just "RSA" or "ED25519".
fn family(key_type: &str) -> String {
    let t = key_type.to_lowercase();
    if t.contains("ed25519") {
        return "ed25519".into();
    }
    if t.contains("ed448") {
        return "ed448".into();
    }
    if t.contains("rsa") {
        return "rsa".into();
    }
    if t.contains("ecdsa") {
        for size in ["256", "384", "521"] {
            if t.contains(size) {
                return format!("ecdsa{size}");
            }
        }
        return "ecdsa".into();
    }
    if t.contains("dss") || t.contains("dsa") {
        return "dsa".into();
    }
    t
}

fn fp_format(fp: &str) -> &'static str {
    if fp.starts_with("SHA256:") {
        "sha256"
    } else {
        "md5"
    }
}

fn same_kind(e: &Entry, host: &str, port: u16, key_type: &str, fp: &str) -> bool {
    if e.host != host || e.port != port {
        return false;
    }
    if fp_format(&e.fingerprint) != fp_format(fp) {
        return false;
    }
    let a = family(&e.key_type);
    let b = family(key_type);
    // A bare "ecdsa" (from an OpenSSH prompt) matches any ECDSA size.
    if a == "ecdsa" || b == "ecdsa" {
        return a.starts_with("ecdsa") && b.starts_with("ecdsa");
    }
    a == b
}

/// The trusted keys: persisted ones plus those trusted for this run only.
/// While `load_error` is set (the file exists but could not be read or
/// parsed) nothing is ever written, so the file is never clobbered.
pub struct KnownHosts {
    path: PathBuf,
    entries: Vec<Entry>,
    session: Vec<Entry>,
    load_error: Option<String>,
    /// Orders `trust_off_lock` writes, which happen outside the store's lock.
    save_gate: Arc<Mutex<()>>,
}

impl KnownHosts {
    /// Reads `path`. A missing file is an empty store; an unreadable or
    /// unparseable one gives an empty read-only store. Never writes.
    pub fn load(path: PathBuf) -> KnownHosts {
        let mut kh = KnownHosts { path, entries: vec![], session: vec![], load_error: None, save_gate: Arc::default() };
        match std::fs::read_to_string(&kh.path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(data) => {
                    if let Some(list) = data.get("hosts").and_then(Value::as_array) {
                        kh.entries = list.iter().filter_map(Entry::from_json).collect();
                    }
                }
                Err(e) => kh.load_error = Some(format!("known_hosts.json could not be parsed: {e}")),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => kh.load_error = Some(format!("known_hosts.json could not be read: {e}")),
        }
        kh
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    fn all(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().chain(self.session.iter())
    }

    /// What `save` would write; `None` while the store is read-only.
    fn render(&self) -> std::io::Result<Option<String>> {
        if self.load_error.is_some() {
            return Ok(None);
        }
        let doc = json!({
            "version": 1,
            "hosts": self.entries.iter().map(Entry::to_json).collect::<Vec<_>>(),
        });
        serde_json::to_string_pretty(&doc).map(Some).map_err(std::io::Error::other)
    }

    #[cfg(test)]
    fn save(&self) -> std::io::Result<()> {
        match self.render()? {
            Some(text) => write_atomic(&self.path, text.as_bytes()),
            None => Ok(()),
        }
    }

    pub fn check(&self, host: &str, port: u16, key_type: &str, fingerprint: &str) -> HostKeyStatus {
        let h = norm_host(host);
        let mut saw_same_kind = false;
        for e in self.all() {
            if !same_kind(e, &h, port, key_type, fingerprint) {
                continue;
            }
            if e.fingerprint == fingerprint {
                return HostKeyStatus::Trusted;
            }
            saw_same_kind = true;
        }
        if saw_same_kind {
            HostKeyStatus::Changed
        } else {
            HostKeyStatus::Unknown
        }
    }

    /// For a changed key: the fingerprint we trust for that kind of key.
    pub fn previous_fingerprint(
        &self,
        host: &str,
        port: u16,
        key_type: &str,
        fingerprint: &str,
    ) -> Option<String> {
        let h = norm_host(host);
        self.all()
            .find(|e| same_kind(e, &h, port, key_type, fingerprint) && e.fingerprint != fingerprint)
            .map(|e| e.fingerprint.clone())
    }

    /// Trusts `fingerprint`, replacing any other key of the same kind. With
    /// `persist: false` the key lives in memory only (a saved old key of the
    /// same kind is still dropped so the next check does not flag it again).
    #[cfg(test)]
    fn trust(
        &mut self,
        host: &str,
        port: u16,
        key_type: &str,
        fingerprint: &str,
        persist: bool,
    ) -> std::io::Result<()> {
        if self.apply_trust(host, port, key_type, fingerprint, persist) {
            self.save()
        } else {
            Ok(())
        }
    }

    /// The in-memory half of `trust`; says whether the file must be rewritten.
    fn apply_trust(
        &mut self,
        host: &str,
        port: u16,
        key_type: &str,
        fingerprint: &str,
        persist: bool,
    ) -> bool {
        let h = norm_host(host);
        let stale = |e: &Entry| same_kind(e, &h, port, key_type, fingerprint);
        self.session.retain(|e| !stale(e));
        let had_persisted = self.entries.iter().any(|e| stale(e));
        let entry = Entry {
            host: h.clone(),
            port,
            key_type: key_type.to_string(),
            fingerprint: fingerprint.to_string(),
            added_at: now_iso(),
        };
        if persist {
            self.entries.retain(|e| !same_kind(e, &h, port, key_type, fingerprint));
            if self.load_error.is_some() {
                self.session.push(entry);
                return false;
            }
            self.entries.push(entry);
            true
        } else {
            if had_persisted {
                self.entries.retain(|e| !same_kind(e, &h, port, key_type, fingerprint));
            }
            self.session.push(entry);
            had_persisted
        }
    }

    /// `trust` for a store behind a mutex, for callers off the runtime (it
    /// fsyncs). Memory follows the file after a successful write; after a
    /// failed one the key is trusted for this run only and the error is
    /// returned. See `write_shared` for the locking.
    pub fn trust_shared(
        hosts: &Mutex<KnownHosts>,
        host: &str,
        port: u16,
        key_type: &str,
        fingerprint: &str,
        persist: bool,
    ) -> std::io::Result<()> {
        Self::write_shared(hosts, |kh, written| {
            kh.apply_trust(host, port, key_type, fingerprint, persist && written)
        })
    }

    /// `remove` for a store behind a mutex; memory changes only after the
    /// file was written.
    pub fn remove_shared(hosts: &Mutex<KnownHosts>, host: &str, port: u16) -> std::io::Result<()> {
        Self::write_shared(hosts, |kh, written| {
            if written {
                kh.drop_host(host, port);
            }
            true
        })
    }

    /// Every writer holds `save_gate` from reading to committing, so writes
    /// never interleave (no stale text, no shared temp file). The store mutex
    /// is held only to plan (`mutate` on a copy, with `written = true`) and to
    /// commit (`mutate` on the store, `written` telling how the write went),
    /// never across the write. Lock order: gate, then the store mutex; nothing
    /// waits for the gate while holding the mutex, which is why the old
    /// `&mut self` writers are gone from the public API.
    fn write_shared(
        hosts: &Mutex<KnownHosts>,
        mutate: impl Fn(&mut KnownHosts, bool) -> bool,
    ) -> std::io::Result<()> {
        let gate = lock(hosts).save_gate.clone();
        let _turn = gate.lock().unwrap_or_else(|e| e.into_inner());
        let planned = {
            let kh = lock(hosts);
            let mut probe = KnownHosts {
                path: kh.path.clone(),
                entries: kh.entries.clone(),
                session: kh.session.clone(),
                load_error: kh.load_error.clone(),
                save_gate: kh.save_gate.clone(),
            };
            if mutate(&mut probe, true) {
                probe.render()?.map(|text| (kh.path.clone(), text))
            } else {
                None
            }
        };
        let written = match planned {
            Some((path, text)) => write_atomic(&path, text.as_bytes()),
            None => Ok(()),
        };
        mutate(&mut lock(hosts), written.is_ok());
        written
    }

    fn drop_host(&mut self, h: &str, port: u16) {
        let h = norm_host(h);
        self.entries.retain(|e| !(e.host == h && e.port == port));
        self.session.retain(|e| !(e.host == h && e.port == port));
    }

    #[cfg(test)]
    fn remove(&mut self, host: &str, port: u16) -> std::io::Result<()> {
        self.drop_host(host, port);
        self.save()
    }

    /// Every fingerprint trusted for `host`:`port`, without duplicates.
    pub fn fingerprints_for(&self, host: &str, port: u16) -> Vec<String> {
        let h = norm_host(host);
        let mut out: Vec<String> = vec![];
        for e in self.all().filter(|e| e.host == h && e.port == port) {
            if !out.contains(&e.fingerprint) {
                out.push(e.fingerprint.clone());
            }
        }
        out
    }
}

/// One open host-key question and the callers waiting on it.
struct InFlight {
    request: u64,
    waiters: usize,
    result: watch::Receiver<Option<bool>>,
    /// Dropped to stop the task awaiting the prompter.
    _stop: oneshot::Sender<()>,
}

type InFlightMap = Arc<Mutex<HashMap<String, InFlight>>>;

/// Asks `KnownHosts` and, for unknown or changed keys, the `Prompter`.
pub struct HostKeyVerifier {
    hosts: Arc<Mutex<KnownHosts>>,
    prompter: Arc<dyn Prompter>,
    in_flight: InFlightMap,
    next_request: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One caller waiting on an in-flight prompt. When it stops waiting before
/// the answer (cancelled or dropped) and it was the last waiter, the prompt
/// is withdrawn and cancelled with the prompter.
struct Waiter {
    map: InFlightMap,
    prompter: Arc<dyn Prompter>,
    key: String,
    request: u64,
}

impl Drop for Waiter {
    fn drop(&mut self) {
        let mut map = lock(&self.map);
        let Some(entry) = map.get_mut(&self.key) else { return };
        if entry.request != self.request {
            return;
        }
        entry.waiters -= 1;
        if entry.waiters == 0 {
            map.remove(&self.key);
            drop(map);
            self.prompter.cancel(self.request);
        }
    }
}

/// The key a trust decision is about.
struct Subject {
    host: String,
    port: u16,
    key_type: String,
    fingerprint: String,
}

impl HostKeyVerifier {
    pub fn new(hosts: Arc<Mutex<KnownHosts>>, prompter: Arc<dyn Prompter>) -> HostKeyVerifier {
        HostKeyVerifier {
            hosts,
            prompter,
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            next_request: AtomicU64::new(1),
        }
    }

    /// Returns whether to proceed with `host`:`port` presenting `fingerprint`.
    /// When `cancel` turns `true` (or its sender is dropped) while the user
    /// is being asked, returns `false` at once; an answer arriving later is
    /// ignored and nothing is saved. Must run inside a Tokio runtime.
    #[allow(clippy::too_many_arguments)]
    pub async fn verify(
        &self,
        host: &str,
        port: u16,
        key_type: &str,
        fingerprint: &str,
        via: Option<String>,
        session: Option<u64>,
        mut cancel: watch::Receiver<bool>,
    ) -> bool {
        let (status, previous) = {
            let hosts = lock(&self.hosts);
            let status = hosts.check(host, port, key_type, fingerprint);
            let previous = if status == HostKeyStatus::Changed {
                hosts.previous_fingerprint(host, port, key_type, fingerprint)
            } else {
                None
            };
            (status, previous)
        };
        if status == HostKeyStatus::Trusted {
            return true;
        }
        if *cancel.borrow() {
            return false;
        }

        // Several tabs opening the same server at once get one dialog.
        let key = format!("{}:{}:{}", norm_host(host), port, fingerprint);
        // The lock is released before any await, so this future stays Send.
        let (mut result, request) = {
            let mut map = lock(&self.in_flight);
            match map.get_mut(&key) {
                Some(entry) => {
                    entry.waiters += 1;
                    (entry.result.clone(), entry.request)
                }
                None => {
                    let request = self.next_request.fetch_add(1, Ordering::Relaxed);
                    let (tx, rx) = watch::channel(None);
                    let (stop_tx, stop_rx) = oneshot::channel();
                    let answer = self.prompter.host_key(HostKeyPrompt {
                        host: host.to_string(),
                        port,
                        key_type: key_type.to_string(),
                        fingerprint: fingerprint.to_string(),
                        status,
                        previous_fingerprint: previous,
                        via,
                        request,
                        session,
                    });
                    map.insert(
                        key.clone(),
                        InFlight { request, waiters: 1, result: rx.clone(), _stop: stop_tx },
                    );
                    let subject = Subject {
                        host: host.to_string(),
                        port,
                        key_type: key_type.to_string(),
                        fingerprint: fingerprint.to_string(),
                    };
                    tokio::spawn(settle(
                        self.in_flight.clone(),
                        self.hosts.clone(),
                        key.clone(),
                        request,
                        subject,
                        answer,
                        stop_rx,
                        tx,
                    ));
                    (rx, request)
                }
            }
        };
        let _waiter =
            Waiter { map: self.in_flight.clone(), prompter: self.prompter.clone(), key, request };
        tokio::select! {
            r = result.wait_for(|v| v.is_some()) => match r {
                Ok(v) => (*v).unwrap_or(false),
                Err(_) => false,
            },
            _ = cancel.wait_for(|c| *c) => false,
        }
    }
}

/// Awaits the user's answer and, if the prompt was not withdrawn meanwhile,
/// records the trust and tells every waiter. The check and the save happen
/// under the in-flight lock, so a cancelled prompt never saves.
#[allow(clippy::too_many_arguments)]
async fn settle(
    map: InFlightMap,
    hosts: Arc<Mutex<KnownHosts>>,
    key: String,
    request: u64,
    subject: Subject,
    answer: oneshot::Receiver<HostKeyDecision>,
    stop: oneshot::Receiver<()>,
    tx: watch::Sender<Option<bool>>,
) {
    let decision = tokio::select! {
        d = answer => d.unwrap_or(HostKeyDecision::Reject),
        _ = stop => return,
    };
    // The identity check and the removal happen under the lock with no await
    // in between, so a prompt withdrawn earlier never reaches the save.
    let persist = {
        let mut map = lock(&map);
        match map.get(&key) {
            Some(entry) if entry.request == request => {}
            _ => return,
        }
        map.remove(&key);
        match decision {
            HostKeyDecision::Reject => {
                let _ = tx.send(Some(false));
                return;
            }
            HostKeyDecision::TrustAlways => true,
            HostKeyDecision::TrustOnce => false,
        }
    };
    // The save fsyncs, so it runs on a blocking thread. A failed save still
    // leaves the key trusted in memory; the user decided to proceed.
    let Subject { host, port, key_type, fingerprint } = subject;
    let _ = tokio::task::spawn_blocking(move || {
        let _ = KnownHosts::trust_shared(&hosts, &host, port, &key_type, &fingerprint, persist);
    })
    .await;
    let _ = tx.send(Some(true));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    const FP_A: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const FP_B: &str = "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
    const ED: &str = "ssh-ed25519";

    fn store() -> (tempfile::TempDir, PathBuf, KnownHosts) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts.json");
        let kh = KnownHosts::load(path.clone());
        (dir, path, kh)
    }

    #[test]
    fn unknown_then_trusted_then_changed() {
        let (_d, _p, mut kh) = store();
        assert_eq!(kh.check("Host.Example", 22, ED, "SHA256:aaa"), HostKeyStatus::Unknown);
        kh.trust("Host.Example", 22, ED, "SHA256:aaa", true).unwrap();
        assert_eq!(kh.check("Host.Example", 22, ED, "SHA256:aaa"), HostKeyStatus::Trusted);
        assert_eq!(kh.check("host.example", 22, ED, "SHA256:aaa"), HostKeyStatus::Trusted);
        assert_eq!(kh.check("host.example", 22, ED, "SHA256:bbb"), HostKeyStatus::Changed);
        assert_eq!(
            kh.previous_fingerprint("host.example", 22, ED, "SHA256:bbb"),
            Some("SHA256:aaa".to_string())
        );
    }

    #[test]
    fn rsa_algorithm_names_share_one_key() {
        let (_d, _p, mut kh) = store();
        kh.trust("h", 22, "rsa-sha2-512", FP_A, true).unwrap();
        assert_eq!(kh.check("h", 22, "ssh-rsa", FP_A), HostKeyStatus::Trusted);
        assert_eq!(kh.check("h", 22, "rsa-sha2-256", FP_B), HostKeyStatus::Changed);
    }

    #[test]
    fn a_different_key_family_or_port_is_unknown_not_changed() {
        let (_d, _p, mut kh) = store();
        kh.trust("h", 22, ED, FP_A, true).unwrap();
        assert_eq!(kh.check("h", 22, "ecdsa-sha2-nistp256", FP_B), HostKeyStatus::Unknown);
        assert_eq!(kh.check("h", 2222, ED, FP_B), HostKeyStatus::Unknown);
    }

    #[test]
    fn an_md5_fingerprint_is_not_compared_against_a_sha256_one() {
        let (_d, _p, mut kh) = store();
        kh.trust("h", 22, "ssh-rsa", FP_A, true).unwrap();
        let md5 = "MD5:12:34:56:78:9a:bc:de:f0:12:34:56:78:9a:bc:de:f0";
        assert_eq!(kh.check("h", 22, "RSA", md5), HostKeyStatus::Unknown);
    }

    #[test]
    fn a_bare_ecdsa_matches_any_ecdsa_size() {
        let (_d, _p, mut kh) = store();
        kh.trust("h", 22, "ecdsa-sha2-nistp384", FP_A, true).unwrap();
        assert_eq!(kh.check("h", 22, "ECDSA", FP_B), HostKeyStatus::Changed);
        assert_eq!(kh.check("h", 22, "ecdsa-sha2-nistp256", FP_B), HostKeyStatus::Unknown);
    }

    #[test]
    fn trusted_keys_survive_a_reload() {
        let (_d, path, mut kh) = store();
        kh.trust("h", 22, ED, FP_A, true).unwrap();
        let again = KnownHosts::load(path.clone());
        assert!(again.load_error().is_none());
        assert_eq!(again.check("h", 22, ED, FP_A), HostKeyStatus::Trusted);
        assert_eq!(again.fingerprints_for("h", 22), vec![FP_A.to_string()]);
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["version"], 1);
        let e = &v["hosts"][0];
        assert_eq!(e["host"], "h");
        assert_eq!(e["port"], 22);
        assert_eq!(e["keyType"], ED);
        assert_eq!(e["fingerprint"], FP_A);
        let at = e["addedAt"].as_str().unwrap();
        assert!(chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%dT%H:%M:%S%.f").is_ok(), "{at}");
        assert_eq!(at.split('.').nth(1).map(str::len), Some(6));
    }

    #[test]
    fn trust_once_is_not_written_to_disk() {
        let (_d, path, mut kh) = store();
        kh.trust("h", 22, ED, FP_A, false).unwrap();
        assert_eq!(kh.check("h", 22, ED, FP_A), HostKeyStatus::Trusted);
        assert!(!path.exists());
        let again = KnownHosts::load(path);
        assert_eq!(again.check("h", 22, ED, FP_A), HostKeyStatus::Unknown);
    }

    #[test]
    fn trust_once_on_a_changed_key_drops_the_saved_old_key() {
        let (_d, path, mut kh) = store();
        kh.trust("h", 22, ED, FP_A, true).unwrap();
        kh.trust("h", 22, ED, FP_B, false).unwrap();
        assert_eq!(kh.check("h", 22, ED, FP_B), HostKeyStatus::Trusted);
        assert_eq!(kh.check("h", 22, ED, FP_A), HostKeyStatus::Changed);
        let again = KnownHosts::load(path);
        assert_eq!(again.check("h", 22, ED, FP_A), HostKeyStatus::Unknown);
        assert_eq!(again.check("h", 22, ED, FP_B), HostKeyStatus::Unknown);
    }

    #[test]
    fn trust_always_replaces_the_old_key_of_the_same_kind() {
        let (_d, path, mut kh) = store();
        kh.trust("h", 22, ED, FP_A, true).unwrap();
        kh.trust("h", 22, "ecdsa-sha2-nistp256", FP_A, true).unwrap();
        kh.trust("h", 22, ED, FP_B, true).unwrap();
        assert_eq!(kh.fingerprints_for("h", 22), vec![FP_A.to_string(), FP_B.to_string()]);
        assert_eq!(kh.check("h", 22, ED, FP_A), HostKeyStatus::Changed);
        let again = KnownHosts::load(path);
        assert_eq!(again.check("h", 22, ED, FP_B), HostKeyStatus::Trusted);
        assert_eq!(again.check("h", 22, ED, FP_A), HostKeyStatus::Changed);
    }

    #[test]
    fn remove_forgets_a_host() {
        let (_d, path, mut kh) = store();
        kh.trust("H", 22, ED, FP_A, true).unwrap();
        kh.trust("h", 22, "ssh-rsa", FP_B, false).unwrap();
        kh.remove("h", 22).unwrap();
        assert_eq!(kh.check("h", 22, ED, FP_A), HostKeyStatus::Unknown);
        assert_eq!(kh.check("h", 22, "ssh-rsa", FP_B), HostKeyStatus::Unknown);
        assert_eq!(KnownHosts::load(path).check("h", 22, ED, FP_A), HostKeyStatus::Unknown);
    }

    #[test]
    fn an_unparseable_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts.json");
        std::fs::write(&path, "{not json").unwrap();
        let mut kh = KnownHosts::load(path.clone());
        assert!(kh.load_error().is_some());
        kh.trust("h", 22, ED, FP_A, true).unwrap();
        kh.remove("x", 22).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not json");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn read_only_mode_keeps_trust_in_memory_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts.json");
        std::fs::write(&path, "[[[").unwrap();
        let mut kh = KnownHosts::load(path.clone());
        kh.trust("h", 22, ED, FP_A, true).unwrap();
        assert_eq!(kh.check("h", 22, ED, FP_A), HostKeyStatus::Trusted);
        kh.trust("h", 22, ED, FP_B, false).unwrap();
        assert_eq!(kh.check("h", 22, ED, FP_B), HostKeyStatus::Trusted);
        kh.remove("h", 22).unwrap();
        assert_eq!(kh.check("h", 22, ED, FP_B), HostKeyStatus::Unknown);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[[[");
    }

    #[test]
    fn missing_file_loads_empty_and_is_not_created() {
        let (_d, path, kh) = store();
        assert!(kh.load_error().is_none());
        assert!(!path.exists());
    }

    #[test]
    fn entries_missing_fields_are_skipped_and_added_at_is_lenient() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts.json");
        let body = r#"{"version":1,"hosts":[
            {"host":"a","port":22,"keyType":"ssh-ed25519","fingerprint":"SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},
            {"host":"b","port":"22","keyType":"ssh-ed25519","fingerprint":"SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},
            {"host":"c","port":22,"keyType":"ssh-ed25519"},
            "junk",
            {"host":"d","port":22,"keyType":"ssh-ed25519","fingerprint":"SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB","addedAt":"2025-01-02T03:04:05.000000"}
        ]}"#;
        std::fs::write(&path, body).unwrap();
        let kh = KnownHosts::load(path);
        assert!(kh.load_error().is_none());
        assert_eq!(kh.check("a", 22, ED, FP_A), HostKeyStatus::Trusted);
        assert_eq!(kh.check("b", 22, ED, FP_A), HostKeyStatus::Unknown);
        assert_eq!(kh.check("c", 22, ED, FP_A), HostKeyStatus::Unknown);
        assert_eq!(kh.check("d", 22, ED, FP_B), HostKeyStatus::Trusted);
    }

    struct Scripted {
        calls: AtomicUsize,
        decision: HostKeyDecision,
        delay_ms: u64,
        seen: Mutex<Vec<HostKeyPrompt>>,
    }

    impl Scripted {
        fn new(decision: HostKeyDecision, delay_ms: u64) -> Arc<Scripted> {
            Arc::new(Scripted {
                calls: AtomicUsize::new(0),
                decision,
                delay_ms,
                seen: Mutex::new(vec![]),
            })
        }
    }

    impl Prompter for Scripted {
        fn host_key(&self, prompt: HostKeyPrompt) -> tokio::sync::oneshot::Receiver<HostKeyDecision> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push(prompt);
            let (tx, rx) = tokio::sync::oneshot::channel();
            let (d, ms) = (self.decision, self.delay_ms);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(ms)).await;
                let _ = tx.send(d);
            });
            rx
        }
    }

    struct Dropper;
    impl Prompter for Dropper {
        fn host_key(&self, _p: HostKeyPrompt) -> tokio::sync::oneshot::Receiver<HostKeyDecision> {
            let (_tx, rx) = tokio::sync::oneshot::channel();
            rx
        }
    }

    fn shared(path: PathBuf) -> Arc<Mutex<KnownHosts>> {
        Arc::new(Mutex::new(KnownHosts::load(path)))
    }

    #[tokio::test]
    async fn verify_asks_once_for_concurrent_connections_to_the_same_host() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        let p = Scripted::new(HostKeyDecision::TrustAlways, 50);
        let v = HostKeyVerifier::new(hosts, p.clone());
        let (a, b, c) = tokio::join!(
            v.verify("h", 22, ED, FP_A, None, None, never()),
            v.verify("h", 22, ED, FP_A, None, None, never()),
            v.verify("H", 22, ED, FP_A, None, None, never()),
        );
        assert!(a && b && c);
        assert_eq!(p.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn reject_all_refuses_unknown_and_changed_keys_but_accepts_trusted_ones() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        let v = HostKeyVerifier::new(hosts.clone(), Arc::new(RejectAll));
        assert!(!v.verify("h", 22, ED, FP_A, None, None, never()).await);
        hosts.lock().unwrap().trust("h", 22, ED, FP_A, true).unwrap();
        assert!(v.verify("h", 22, ED, FP_A, None, None, never()).await);
        assert!(!v.verify("h", 22, ED, FP_B, None, None, never()).await);
    }

    #[tokio::test]
    async fn a_dropped_prompt_counts_as_reject() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        let v = HostKeyVerifier::new(hosts.clone(), Arc::new(Dropper));
        assert!(!v.verify("h", 22, ED, FP_A, None, None, never()).await);
        assert_eq!(hosts.lock().unwrap().check("h", 22, ED, FP_A), HostKeyStatus::Unknown);
    }

    #[tokio::test]
    async fn trusted_key_passes_without_a_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        hosts.lock().unwrap().trust("h", 22, ED, FP_A, true).unwrap();
        let p = Scripted::new(HostKeyDecision::Reject, 0);
        let v = HostKeyVerifier::new(hosts, p.clone());
        assert!(v.verify("h", 22, ED, FP_A, None, None, never()).await);
        assert_eq!(p.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn trust_does_not_block_the_runtime() {
        let dir = tempfile::tempdir().unwrap();
        // The test hook in `write_atomic` makes this file's write take 300 ms.
        let path = dir.path().join(crate::fsio::SLOW_WRITE_FILE);
        let p = Scripted::new(HostKeyDecision::TrustAlways, 0);
        let v = HostKeyVerifier::new(shared(path.clone()), p);
        let ticks = Arc::new(AtomicUsize::new(0));
        let ticker = {
            let ticks = ticks.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_millis(10));
                loop {
                    interval.tick().await;
                    ticks.fetch_add(1, Ordering::SeqCst);
                }
            })
        };
        let started = std::time::Instant::now();
        assert!(v.verify("h", 22, ED, FP_A, None, None, never()).await);
        let took = started.elapsed();
        ticker.abort();
        assert!(took >= Duration::from_millis(250), "the slow write did not happen");
        assert!(
            ticks.load(Ordering::SeqCst) >= 10,
            "the runtime stalled during the write: {} ticks in {took:?}",
            ticks.load(Ordering::SeqCst)
        );
        assert_eq!(KnownHosts::load(path).check("h", 22, ED, FP_A), HostKeyStatus::Trusted);
    }

    #[tokio::test]
    async fn a_remove_during_a_slow_trust_is_not_undone_by_stale_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::fsio::SLOW_WRITE_FILE);
        let hosts = shared(path.clone());
        hosts.lock().unwrap().entries.push(Entry {
            host: "old".into(),
            port: 22,
            key_type: ED.into(),
            fingerprint: FP_B.into(),
            added_at: now_iso(),
        });
        let trust = {
            let hosts = hosts.clone();
            tokio::task::spawn_blocking(move || KnownHosts::trust_shared(&hosts, "h", 22, ED, FP_A, true))
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        let remove = {
            let hosts = hosts.clone();
            tokio::task::spawn_blocking(move || KnownHosts::remove_shared(&hosts, "old", 22))
        };
        trust.await.unwrap().unwrap();
        remove.await.unwrap().unwrap();
        let disk = KnownHosts::load(path);
        assert_eq!(disk.check("h", 22, ED, FP_A), HostKeyStatus::Trusted);
        assert_eq!(disk.check("old", 22, ED, FP_B), HostKeyStatus::Unknown);
        assert_eq!(hosts.lock().unwrap().check("old", 22, ED, FP_B), HostKeyStatus::Unknown);
    }

    #[tokio::test]
    async fn trust_always_stores_the_key_and_passes_the_route() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.json");
        let p = Scripted::new(HostKeyDecision::TrustAlways, 0);
        let v = HostKeyVerifier::new(shared(path.clone()), p.clone());
        assert!(v.verify("h", 22, ED, FP_A, Some("jump".into()), None, never()).await);
        {
            let seen = p.seen.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].status, HostKeyStatus::Unknown);
            assert_eq!(seen[0].via.as_deref(), Some("jump"));
        }
        assert_eq!(KnownHosts::load(path).check("h", 22, ED, FP_A), HostKeyStatus::Trusted);
    }

    #[tokio::test]
    async fn trust_once_allows_this_session_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.json");
        let p = Scripted::new(HostKeyDecision::TrustOnce, 0);
        let v = HostKeyVerifier::new(shared(path.clone()), p.clone());
        assert!(v.verify("h", 22, ED, FP_A, None, None, never()).await);
        assert!(v.verify("h", 22, ED, FP_A, None, None, never()).await);
        assert_eq!(p.calls.load(Ordering::SeqCst), 1);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn reject_does_not_store_anything() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        let v = HostKeyVerifier::new(hosts.clone(), Scripted::new(HostKeyDecision::Reject, 0));
        assert!(!v.verify("h", 22, ED, FP_A, None, None, never()).await);
        assert_eq!(hosts.lock().unwrap().check("h", 22, ED, FP_A), HostKeyStatus::Unknown);
    }

    #[tokio::test]
    async fn changed_key_reports_the_previous_fingerprint_and_replacing_drops_it() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        hosts.lock().unwrap().trust("h", 22, ED, FP_A, true).unwrap();
        let p = Scripted::new(HostKeyDecision::TrustAlways, 0);
        let v = HostKeyVerifier::new(hosts.clone(), p.clone());
        assert!(v.verify("h", 22, ED, FP_B, None, None, never()).await);
        {
            let seen = p.seen.lock().unwrap();
            assert_eq!(seen[0].status, HostKeyStatus::Changed);
            assert_eq!(seen[0].previous_fingerprint.as_deref(), Some(FP_A));
        }
        assert_eq!(hosts.lock().unwrap().fingerprints_for("h", 22), vec![FP_B.to_string()]);
    }

    /// A cancel signal that never fires.
    fn never() -> watch::Receiver<bool> {
        let (tx, rx) = watch::channel(false);
        std::mem::forget(tx);
        rx
    }

    /// Holds every answer until told, and records cancellations.
    #[derive(Default)]
    struct Held {
        seen: Mutex<Vec<HostKeyPrompt>>,
        senders: Mutex<Vec<tokio::sync::oneshot::Sender<HostKeyDecision>>>,
        cancelled: Mutex<Vec<u64>>,
    }

    impl Prompter for Held {
        fn host_key(&self, prompt: HostKeyPrompt) -> tokio::sync::oneshot::Receiver<HostKeyDecision> {
            self.seen.lock().unwrap().push(prompt);
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.senders.lock().unwrap().push(tx);
            rx
        }
        fn cancel(&self, request: u64) {
            self.cancelled.lock().unwrap().push(request);
        }
    }

    async fn until(mut cond: impl FnMut() -> bool) {
        for _ in 0..200 {
            if cond() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("condition not reached");
    }

    #[tokio::test]
    async fn cancel_while_prompting_saves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts.json");
        let hosts = shared(path.clone());
        let p = Arc::new(Held::default());
        let v = Arc::new(HostKeyVerifier::new(hosts.clone(), p.clone()));
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let task = {
            let v = v.clone();
            tokio::spawn(async move { v.verify("h", 22, ED, FP_A, None, Some(7), cancel_rx).await })
        };
        until(|| p.seen.lock().unwrap().len() == 1).await;
        cancel_tx.send(true).unwrap();
        let allowed = tokio::time::timeout(Duration::from_secs(2), task).await.unwrap().unwrap();
        assert!(!allowed);
        let request = p.seen.lock().unwrap()[0].request;
        assert_eq!(*p.cancelled.lock().unwrap(), vec![request]);
        for tx in p.senders.lock().unwrap().drain(..) {
            let _ = tx.send(HostKeyDecision::TrustAlways);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!path.exists());
        assert_eq!(hosts.lock().unwrap().check("h", 22, ED, FP_A), HostKeyStatus::Unknown);
    }

    #[tokio::test]
    async fn cancel_of_one_joined_waiter_keeps_the_prompt_for_the_other() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        let p = Arc::new(Held::default());
        let v = Arc::new(HostKeyVerifier::new(hosts, p.clone()));
        let (c1, r1) = watch::channel(false);
        let (_c2, r2) = watch::channel(false);
        let first = {
            let v = v.clone();
            tokio::spawn(async move { v.verify("h", 22, ED, FP_A, None, Some(1), r1).await })
        };
        until(|| p.seen.lock().unwrap().len() == 1).await;
        let second = {
            let v = v.clone();
            tokio::spawn(async move { v.verify("h", 22, ED, FP_A, None, Some(2), r2).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        c1.send(true).unwrap();
        assert!(!first.await.unwrap());
        assert!(p.cancelled.lock().unwrap().is_empty());
        for tx in p.senders.lock().unwrap().drain(..) {
            let _ = tx.send(HostKeyDecision::TrustOnce);
        }
        assert!(second.await.unwrap());
        assert_eq!(p.seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn prompts_carry_the_session_and_distinct_requests() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = shared(dir.path().join("k.json"));
        let p = Scripted::new(HostKeyDecision::Reject, 0);
        let v = HostKeyVerifier::new(hosts, p.clone());
        assert!(!v.verify("h", 22, ED, FP_A, None, Some(3), never()).await);
        assert!(!v.verify("h", 22, ED, FP_A, None, Some(3), never()).await);
        let seen = p.seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_ne!(seen[0].request, seen[1].request);
        assert!(seen.iter().all(|s| s.session == Some(3)));
    }
}
