use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;

/// Persisted identity of this PC on the NetNodus signaling server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceIdentity {
    pub device_id: String,
    pub device_secret: String,
}

impl DeviceIdentity {
    pub fn formatted_id(&self) -> String {
        format_id(&self.device_id)
    }
}

/// Strips spaces and dashes so "482 915 307" matches "482915307".
pub fn normalize_id(raw: &str) -> String {
    raw.trim().replace([' ', '-'], "")
}

/// Formats a 9-digit ID as "482 915 307".
pub fn format_id(id: &str) -> String {
    let clean = normalize_id(id);
    if clean.len() == 9 {
        format!("{} {} {}", &clean[0..3], &clean[3..6], &clean[6..9])
    } else {
        clean
    }
}

/// Computes a stable, non-editable SHA-256 hardware fingerprint for this PC
/// so the server always assigns the exact same 9-digit ID even after reinstall.
pub fn detect_hardware_id() -> String {
    let raw_seed = read_machine_guid()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "netnodus-unknown-host".to_string());

    let mut hasher = Sha256::new();
    hasher.update(b"netnodus-hw-v1:");
    hasher.update(raw_seed.trim().as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_machine_guid() -> Option<String> {
    #[cfg(windows)]
    {
        let output = Command::new("reg")
            .args([
                "query",
                r"HKLM\SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
            ])
            .output()
            .ok()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if line.contains("MachineGuid") {
                if let Some(val) = line.split_whitespace().last() {
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        fs::read_to_string("/etc/machine-id")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}

/// Persists this PC's 9-digit ID and secret in a local JSON file.
pub struct IdentityStore {
    path: PathBuf,
}

impl IdentityStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<Option<DeviceIdentity>, AppError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|e| AppError::Storage(format!("read {:?}: {e}", self.path)))?;
        if raw.trim().is_empty() {
            return Ok(None);
        }
        let id = serde_json::from_str(&raw)
            .map_err(|e| AppError::Storage(format!("parse {:?}: {e}", self.path)))?;
        Ok(Some(id))
    }

    pub fn save(&self, identity: &DeviceIdentity) -> Result<(), AppError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| AppError::Storage(format!("mkdir {:?}: {e}", parent)))?;
            }
        }
        let data = serde_json::to_string_pretty(identity)
            .map_err(|e| AppError::Storage(format!("serialize: {e}")))?;
        fs::write(&self.path, data)
            .map_err(|e| AppError::Storage(format!("write {:?}: {e}", self.path)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_formats_identity() {
        let dir = tempfile::tempdir().unwrap();
        let store = IdentityStore::new(dir.path().join("identity.json"));
        assert_eq!(store.load().unwrap(), None);

        let id = DeviceIdentity {
            device_id: "482915307".into(),
            device_secret: "secret_xyz".into(),
        };
        assert_eq!(id.formatted_id(), "482 915 307");

        store.save(&id).unwrap();
        assert_eq!(store.load().unwrap(), Some(id));
    }

    #[test]
    fn detects_deterministic_hardware_id() {
        let hw1 = detect_hardware_id();
        let hw2 = detect_hardware_id();
        assert_eq!(hw1.len(), 64);
        assert_eq!(hw1, hw2);
    }
}
