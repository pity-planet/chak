use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityState {
    Available,
    NeedsPermission,
    Unsupported,
    Disconnected,
    Busy,
}

/// One row of the capability registry. Anything not available carries a plain-language reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub state: CapabilityState,
    pub reason: Option<String>,
    /// True when `permissions.open` can take the user to the matching OS settings page.
    pub can_open_settings: bool,
}

impl CapabilityInfo {
    pub fn available(id: &'static str, label: &'static str) -> Self {
        Self { id, label, state: CapabilityState::Available, reason: None, can_open_settings: false }
    }
    pub fn unavailable(
        id: &'static str,
        label: &'static str,
        state: CapabilityState,
        reason: impl Into<String>,
    ) -> Self {
        Self { id, label, state, reason: Some(reason.into()), can_open_settings: false }
    }
    pub fn with_settings(mut self) -> Self {
        self.can_open_settings = true;
        self
    }
}
