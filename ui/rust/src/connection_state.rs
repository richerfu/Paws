#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Stopping,
    Connecting,
    Failed,
    Protected,
    Unprotected,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingOperation {
    Start,
    Stop,
    Restart,
}

impl From<crate::model::VpnAction> for PendingOperation {
    fn from(value: crate::model::VpnAction) -> Self {
        match value {
            crate::model::VpnAction::Start => Self::Start,
            crate::model::VpnAction::Stop => Self::Stop,
            crate::model::VpnAction::Restart => Self::Restart,
        }
    }
}

pub fn connection_state(
    vpn_lifecycle: &str,
    vpn_running: bool,
    network_protected: bool,
    operation: Option<PendingOperation>,
) -> ConnectionState {
    if matches!(operation, Some(PendingOperation::Stop)) {
        return ConnectionState::Stopping;
    }
    if vpn_lifecycle == "starting"
        || matches!(
            operation,
            Some(PendingOperation::Start | PendingOperation::Restart)
        )
    {
        return ConnectionState::Connecting;
    }
    if vpn_lifecycle == "failed" || vpn_lifecycle == "protect-failed" {
        return ConnectionState::Failed;
    }
    if vpn_running && vpn_lifecycle == "connected" && network_protected {
        return ConnectionState::Protected;
    }
    if vpn_running {
        ConnectionState::Unprotected
    } else {
        ConnectionState::Idle
    }
}
