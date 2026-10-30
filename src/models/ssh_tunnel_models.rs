use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TunnelMode {
    #[default]
    #[serde(alias = "directTcpIp")]
    Multiplexed,
    Dedicated,
    DynamicPortForwarding,
}

impl TunnelMode {
    pub const ALL: &'static [TunnelMode] = &[
        TunnelMode::Multiplexed,
        TunnelMode::Dedicated,
        TunnelMode::DynamicPortForwarding,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Multiplexed => "Multiplexed (Shared Master direct-tcpip)",
            Self::Dedicated => "Dedicated Connection",
            Self::DynamicPortForwarding => "Dynamic Port Forwarding (Local Forward)",
        }
    }
}
