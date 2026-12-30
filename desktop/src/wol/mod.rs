use std::net::UdpSocket;
use std::process::Command;

use crate::error::AppError;

/// Parses a MAC address ("AA:BB:CC:DD:EE:FF" or "AA-BB-CC-DD-EE-FF") into 6 bytes.
pub fn parse_mac(mac_str: &str) -> Result<[u8; 6], AppError> {
    let clean = mac_str.trim().replace('-', ":");
    let parts: Vec<&str> = clean.split(':').collect();
    if parts.len() != 6 {
        return Err(AppError::InvalidMac(mac_str.to_string()));
    }
    let mut bytes = [0u8; 6];
    for (i, part) in parts.iter().enumerate() {
        if part.len() != 2 {
            return Err(AppError::InvalidMac(mac_str.to_string()));
        }
        bytes[i] = u8::from_str_radix(part, 16)
            .map_err(|_| AppError::InvalidMac(mac_str.to_string()))?;
    }
    Ok(bytes)
}

/// Formats a valid MAC address as "AA:BB:CC:DD:EE:FF".
pub fn format_mac(bytes: [u8; 6]) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]
    )
}

/// Detects the primary local network adapter's MAC address on Windows.
pub fn detect_local_mac() -> Option<String> {
    #[cfg(windows)]
    {
        let output = Command::new("getmac")
            .args(["/FO", "CSV", "/NH"])
            .output()
            .ok()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            // CSV format: "AA-BB-CC-DD-EE-FF","\Device\Tcpip_{...}"
            let first_col = line.split(',').next()?.trim().trim_matches('"');
            if let Ok(bytes) = parse_mac(first_col) {
                if bytes != [0; 6] {
                    return Some(format_mac(bytes));
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Builds a 102-byte Wake-on-LAN Magic Packet (6x 0xFF + 16x MAC).
pub fn build_magic_packet(mac_str: &str) -> Result<[u8; 102], AppError> {
    let mac = parse_mac(mac_str)?;
    let mut packet = [0u8; 102];
    packet[0..6].fill(0xFF);
    for i in 0..16 {
        let start = 6 + i * 6;
        packet[start..start + 6].copy_from_slice(&mac);
    }
    Ok(packet)
}

/// Sends a Wake-on-LAN Magic Packet via UDP broadcast on port 9.
pub fn wake_lan(mac_address: &str) -> Result<(), AppError> {
    if mac_address.trim().is_empty() {
        return Err(AppError::InvalidMac("device has no registered MAC".into()));
    }
    let packet = build_magic_packet(mac_address)?;
    let socket =
        UdpSocket::bind("0.0.0.0:0").map_err(|e| AppError::Network(format!("udp bind: {e}")))?;
    socket
        .set_broadcast(true)
        .map_err(|e| AppError::Network(format!("set_broadcast: {e}")))?;
    socket
        .send_to(&packet, "255.255.255.255:9")
        .map_err(|e| AppError::Network(format!("udp send wol: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_magic_packet() {
        let pkt = build_magic_packet("AA:BB:CC:11:22:33").unwrap();
        assert_eq!(&pkt[0..6], &[0xFF; 6]);
        assert_eq!(&pkt[6..12], &[0xAA, 0xBB, 0xCC, 0x11, 0x22, 0x33]);
        assert_eq!(&pkt[96..102], &[0xAA, 0xBB, 0xCC, 0x11, 0x22, 0x33]);
    }

    #[test]
    fn rejects_invalid_mac() {
        assert!(build_magic_packet("bad-mac").is_err());
    }
}
