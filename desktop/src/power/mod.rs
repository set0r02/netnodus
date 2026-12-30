use std::process::Command;

use serde::{Deserialize, Serialize};
use tracing::info;

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    Shutdown,
    Restart,
    Sleep,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerCommand {
    pub action: PowerAction,
}

/// Executes a remote power command on this PC (only called inside an accepted Host session).
pub fn execute(action: PowerAction) -> Result<(), AppError> {
    info!("Executing remote power action: {:?}", action);
    #[cfg(windows)]
    {
        let status = match action {
            PowerAction::Shutdown => Command::new("shutdown")
                .args(["/s", "/t", "5", "/c", "NetNodus remote shutdown"])
                .status(),
            PowerAction::Restart => Command::new("shutdown")
                .args(["/r", "/t", "5", "/c", "NetNodus remote restart"])
                .status(),
            PowerAction::Sleep => Command::new("rundll32.exe")
                .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                .status(),
        }
        .map_err(|e| AppError::Input(format!("failed to invoke power command: {e}")))?;

        if !status.success() {
            return Err(AppError::Input(format!(
                "power command exited with status: {status}"
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        Err(AppError::Input(
            "remote power control is currently implemented for Windows".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_power_commands() {
        let cmd = PowerCommand {
            action: PowerAction::Shutdown,
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert_eq!(json, r#"{"action":"shutdown"}"#);
        let parsed: PowerCommand = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.action, PowerAction::Shutdown);
    }
}
