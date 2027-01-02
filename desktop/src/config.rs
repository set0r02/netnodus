use std::env;
use std::path::PathBuf;

use crate::identity;
use crate::wol;

/// Runtime configuration for the NetNodus PC agent and client.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub server_ws_url: String,
    pub identity_file: PathBuf,
    pub hardware_id: String,
    pub device_name: String,
    pub mac_address: String,
    pub stream_fps: u8,
    pub jpeg_quality: u8,
    pub max_stream_width: u32,
}

impl AppConfig {
    pub fn load() -> Self {
        let server_ws_url = env::var("NETNODUS_SERVER_URL")
            .unwrap_or_else(|_| "wss://netnodus.duckdns.org/ws".to_string());
        let identity_file = env::var("NETNODUS_IDENTITY_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| default_identity_path());
        let hardware_id = env::var("NETNODUS_HARDWARE_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(identity::detect_hardware_id);
        let device_name = env::var("NETNODUS_DEVICE_NAME")
            .or_else(|_| env::var("COMPUTERNAME"))
            .or_else(|_| env::var("HOSTNAME"))
            .unwrap_or_else(|_| "NetNodus PC".to_string());
        let mac_address = env::var("NETNODUS_MAC_ADDRESS")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(wol::detect_local_mac)
            .unwrap_or_default();
        let stream_fps = env::var("NETNODUS_FPS")
            .ok()
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(30)
            .clamp(15, 60);
        let jpeg_quality = env::var("NETNODUS_JPEG_QUALITY")
            .ok()
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(65)
            .clamp(40, 95);
        // 1600px max width gives crisp text with ~6x lower bandwidth and near-zero input latency.
        let max_stream_width = env::var("NETNODUS_MAX_WIDTH")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1600);

        Self {
            server_ws_url,
            identity_file,
            hardware_id,
            device_name,
            mac_address,
            stream_fps,
            jpeg_quality,
            max_stream_width,
        }
    }
}

fn default_identity_path() -> PathBuf {
    if let Ok(appdata) = env::var("APPDATA") {
        PathBuf::from(appdata).join("NetNodus").join("identity.json")
    } else {
        PathBuf::from("data/identity.json")
    }
}
