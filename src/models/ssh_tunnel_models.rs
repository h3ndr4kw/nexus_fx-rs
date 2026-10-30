use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TunnelMode {
    #[default]
    Multiplexed,
    Dedicated,
}

impl TunnelMode {
    pub const ALL: &'static [TunnelMode] = &[TunnelMode::Multiplexed, TunnelMode::Dedicated];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Multiplexed => "Multiplexed (Shared Master Connection)",
            Self::Dedicated => "Dedicated Connection",
        }
    }
}
