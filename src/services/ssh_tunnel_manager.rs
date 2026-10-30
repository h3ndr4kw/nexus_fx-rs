use std::collections::HashMap;
use std::net::TcpListener;

use uuid::Uuid;

use crate::models::ssh_tunnel_models::TunnelMode;
use crate::services::session_manager::ResolvedSshRoute;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TunnelKey {
    pub jump_host: String,
    pub jump_port: u16,
    pub jump_username: String,
    pub auth_fingerprint: String,
    pub tunnel_mode: TunnelMode,
    /// Only populated when `tunnel_mode == TunnelMode::Dedicated` so each dedicated session gets its own entry.
    pub dedicated_nonce: Option<String>,
}

impl TunnelKey {
    pub fn from_route(route: &ResolvedSshRoute) -> Option<Self> {
        let jump_host = route.jump_host.as_ref()?.trim().to_lowercase();
        if jump_host.is_empty() {
            return None;
        }
        let jump_username = route
            .jump_username
            .as_deref()
            .unwrap_or("root")
            .trim()
            .to_string();
        let jump_password = route.jump_password.as_deref().unwrap_or("");
        let auth_fingerprint = format!("pw_len_{}_{}", jump_password.len(), jump_username);
        let tunnel_mode = route.target_session.tunnel_mode;
        let dedicated_nonce = if tunnel_mode == TunnelMode::Dedicated {
            Some(Uuid::new_v4().simple().to_string())
        } else {
            None
        };

        Some(Self {
            jump_host,
            jump_port: route.jump_port,
            jump_username,
            auth_fingerprint,
            tunnel_mode,
            dedicated_nonce,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelLease {
    pub lease_id: String,
    pub tunnel_id: String,
    pub key: TunnelKey,
    pub target_host: String,
    pub target_port: u16,
    /// Populated when `TunnelMode::DynamicPortForwarding` binds a local ephemeral loopback port.
    pub local_forward_port: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct ActiveTunnelEntry {
    pub tunnel_id: String,
    pub key: TunnelKey,
    pub ref_count: usize,
    pub local_forward_port: Option<u16>,
}

#[derive(Debug, Default)]
pub struct SshTunnelManager {
    active_tunnels: HashMap<TunnelKey, ActiveTunnelEntry>,
    active_leases: HashMap<String, TunnelKey>,
}

impl SshTunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_tunnel_count(&self) -> usize {
        self.active_tunnels.len()
    }

    pub fn ref_count_for(&self, key: &TunnelKey) -> usize {
        self.active_tunnels
            .get(key)
            .map(|e| e.ref_count)
            .unwrap_or(0)
    }

    pub fn acquire_lease(&mut self, route: &ResolvedSshRoute) -> Option<TunnelLease> {
        let key = TunnelKey::from_route(route)?;
        let entry = self.active_tunnels.entry(key.clone()).or_insert_with(|| {
            let local_port = if key.tunnel_mode == TunnelMode::DynamicPortForwarding {
                allocate_ephemeral_loopback_port()
            } else {
                None
            };
            ActiveTunnelEntry {
                tunnel_id: format!("tun_{}", Uuid::new_v4().simple()),
                key: key.clone(),
                ref_count: 0,
                local_forward_port: local_port,
            }
        });

        entry.ref_count += 1;
        let lease_id = format!("lease_{}", Uuid::new_v4().simple());
        self.active_leases.insert(lease_id.clone(), key.clone());

        Some(TunnelLease {
            lease_id,
            tunnel_id: entry.tunnel_id.clone(),
            key,
            target_host: route.target_session.host.clone(),
            target_port: route.target_session.port,
            local_forward_port: entry.local_forward_port,
        })
    }

    pub fn release_lease(&mut self, lease_id: &str) -> bool {
        let Some(key) = self.active_leases.remove(lease_id) else {
            return false;
        };
        let mut should_remove = false;
        if let Some(entry) = self.active_tunnels.get_mut(&key) {
            entry.ref_count = entry.ref_count.saturating_sub(1);
            if entry.ref_count == 0 {
                should_remove = true;
            }
        }
        if should_remove {
            self.active_tunnels.remove(&key);
        }
        true
    }
}

fn allocate_ephemeral_loopback_port() -> Option<u16> {
    TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|addr| addr.port())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::session_models::{JumpHostMode, SessionProfile};

    fn sample_jump_route(target_name: &str, target_ip: &str, mode: TunnelMode) -> ResolvedSshRoute {
        let mut target = SessionProfile::new_ssh(target_name, target_ip, 22, "admin");
        target.jump_host_mode = JumpHostMode::CustomJumpHost;
        target.tunnel_mode = mode;
        ResolvedSshRoute {
            target_session: target,
            jump_host: Some("10.0.0.254".to_string()),
            jump_port: 2222,
            jump_fallback_host: Some("10.0.0.253".to_string()),
            jump_username: Some("bastion".to_string()),
            jump_password: Some("secret".to_string()),
        }
    }

    #[test]
    fn multiplexed_jump_sessions_share_tunnel_and_ref_count_teardown_works() {
        let mut mgr = SshTunnelManager::new();
        let route_a = sample_jump_route("NODE_A", "192.168.10.1", TunnelMode::Multiplexed);
        let route_b = sample_jump_route("NODE_B", "192.168.10.2", TunnelMode::Multiplexed);

        let lease_a = mgr.acquire_lease(&route_a).expect("lease A");
        let lease_b = mgr.acquire_lease(&route_b).expect("lease B");

        assert_eq!(lease_a.tunnel_id, lease_b.tunnel_id);
        assert_eq!(mgr.active_tunnel_count(), 1);
        assert_eq!(mgr.ref_count_for(&lease_a.key), 2);

        assert!(mgr.release_lease(&lease_a.lease_id));
        assert_eq!(mgr.active_tunnel_count(), 1);
        assert_eq!(mgr.ref_count_for(&lease_b.key), 1);

        assert!(mgr.release_lease(&lease_b.lease_id));
        assert_eq!(mgr.active_tunnel_count(), 0);
    }

    #[test]
    fn dynamic_port_forwarding_allocates_local_loopback_port_and_dedicated_creates_distinct_tunnels() {
        let mut mgr = SshTunnelManager::new();
        let dyn_route =
            sample_jump_route("NODE_DYN", "192.168.10.5", TunnelMode::DynamicPortForwarding);
        let lease_dyn = mgr.acquire_lease(&dyn_route).expect("dyn lease");
        assert!(lease_dyn.local_forward_port.unwrap_or(0) > 0);

        let ded_1 = sample_jump_route("DED_1", "192.168.10.6", TunnelMode::Dedicated);
        let ded_2 = sample_jump_route("DED_2", "192.168.10.7", TunnelMode::Dedicated);
        let l1 = mgr.acquire_lease(&ded_1).unwrap();
        let l2 = mgr.acquire_lease(&ded_2).unwrap();
        assert_ne!(l1.tunnel_id, l2.tunnel_id);
        assert_eq!(mgr.active_tunnel_count(), 3);
    }
}
