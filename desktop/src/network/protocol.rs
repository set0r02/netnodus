use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod msg_type {
    pub const REGISTER: &str = "register";
    pub const REGISTERED: &str = "registered";
    pub const PING: &str = "ping";
    pub const PONG: &str = "pong";
    pub const DEVICE_STATUS_REQUEST: &str = "device_status_request";
    pub const DEVICE_STATUS: &str = "device_status";
    pub const CONNECT_REQUEST: &str = "connect_request";
    pub const INCOMING_CONNECTION: &str = "incoming_connection";
    pub const CONNECT_RESPONSE: &str = "connect_response";
    pub const SIGNAL: &str = "signal";
    pub const DISCONNECT: &str = "disconnect";
    pub const LOCATION_REQUEST: &str = "location_request";
    pub const LOCATION_RESPONSE: &str = "location_response";
    pub const WOL_REQUEST: &str = "wol_request";
    pub const WOL_INFO: &str = "wol_info";
    pub const RING_REQUEST: &str = "ring_request";
    pub const POWER_COMMAND: &str = "power_command";
    pub const ERROR: &str = "error";
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

impl Envelope {
    pub fn new<T: Serialize>(msg_type: &str, payload: &T) -> Result<Self, serde_json::Error> {
        Ok(Self {
            msg_type: msg_type.to_string(),
            payload: Some(serde_json::to_value(payload)?),
        })
    }

    pub fn empty(msg_type: &str) -> Self {
        Self {
            msg_type: msg_type.to_string(),
            payload: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardware_id: Option<String>,
    pub device_name: String,
    pub platform: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac_address: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStatusRequest {
    pub target_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStatusResponse {
    pub target_id: String,
    pub online: bool,
    pub device_name: String,
    pub platform: String,
    #[serde(default)]
    pub mac_address: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisteredResponse {
    pub device_id: String,
    pub device_secret: String,
    pub server_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectRequest {
    pub target_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingConnection {
    pub session_id: String,
    pub from_id: String,
    pub from_name: String,
    pub from_platform: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectResponse {
    pub session_id: String,
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalMessage {
    pub session_id: String,
    pub signal_type: String,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisconnectMessage {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocationRequest {
    pub target_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocationResponse {
    pub target_id: String,
    pub online: bool,
    pub lat: f64,
    pub lng: f64,
    #[serde(default)]
    pub accuracy: f64,
    #[serde(default)]
    pub battery: i32,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WolRequest {
    pub target_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WolInfo {
    pub target_id: String,
    pub mac_address: String,
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RingRequest {
    pub target_id: String,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerCommandMessage {
    pub from_id: String,
    pub from_platform: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorMessage {
    pub code: String,
    pub message: String,
}
