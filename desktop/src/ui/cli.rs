use std::fs;
use std::path::Path;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use tokio::io::{self, AsyncBufReadExt, BufReader};
use tracing::{error, info, warn};

use crate::capture;
use crate::config::AppConfig;
use crate::error::AppError;
use crate::identity::{format_id, normalize_id, DeviceIdentity, IdentityStore};
use crate::input::{InputEvent, MouseButton};
use crate::network::protocol::{
    msg_type, ConnectRequest, ConnectResponse, DeviceStatusRequest, DeviceStatusResponse,
    DisconnectMessage, Envelope, ErrorMessage, IncomingConnection, LocationRequest,
    LocationResponse, RegisterRequest, RegisteredResponse, SignalMessage, WolInfo, WolRequest,
};
use crate::network::signaling::SignalingClient;
use crate::power::{self, PowerAction, PowerCommand};
use crate::session::{ActiveSession, FramePacket, Role};
use crate::wol;

/// Interactive terminal frontend for live PC↔PC remote access, screenshots, WoL, and location lookup.
pub async fn run(config: AppConfig, identity_store: IdentityStore) -> Result<(), AppError> {
    info!("Connecting to NetNodus server at {}", config.server_ws_url);
    let mut client = SignalingClient::connect(&config.server_ws_url).await?;

    let saved = identity_store.load()?;
    let reg_req = RegisterRequest {
        device_id: saved.as_ref().map(|i| i.device_id.clone()),
        device_secret: saved.as_ref().map(|i| i.device_secret.clone()),
        hardware_id: Some(config.hardware_id.clone()),
        device_name: config.device_name.clone(),
        platform: std::env::consts::OS.to_string(),
        mac_address: (!config.mac_address.is_empty()).then(|| config.mac_address.clone()),
    };
    client.send(
        Envelope::new(msg_type::REGISTER, &reg_req)
            .map_err(|e| AppError::Network(e.to_string()))?,
    )?;

    let mut stdin_lines = BufReader::new(io::stdin()).lines();
    let mut pending_session_id: Option<String> = None;
    let mut active_session: Option<ActiveSession> = None;
    let mut frames_received: u64 = 0;

    print_help();

    loop {
        tokio::select! {
            server_msg = client.recv() => {
                match server_msg {
                    Some(env) => handle_server_message(
                        env,
                        &config,
                        &identity_store,
                        &mut pending_session_id,
                        &mut active_session,
                        &mut frames_received,
                    ),
                    None => {
                        warn!("Disconnected from signaling server.");
                        break;
                    }
                }
            }
            line_res = stdin_lines.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        if !handle_command(
                            &line,
                            &config,
                            &client,
                            &mut pending_session_id,
                            &mut active_session,
                            &mut frames_received,
                        ) {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        error!("stdin error: {e}");
                        break;
                    }
                }
            }
        }
    }

    if let Some(mut sess) = active_session {
        sess.stop();
    }
    Ok(())
}

fn handle_server_message(
    env: Envelope,
    config: &AppConfig,
    identity_store: &IdentityStore,
    pending_session_id: &mut Option<String>,
    active_session: &mut Option<ActiveSession>,
    frames_received: &mut u64,
) {
    match env.msg_type.as_str() {
        msg_type::REGISTERED => {
            if let Some(payload) = env.payload {
                if let Ok(reg) = serde_json::from_value::<RegisteredResponse>(payload) {
                    let id = DeviceIdentity {
                        device_id: reg.device_id,
                        device_secret: reg.device_secret,
                    };
                    if let Err(e) = identity_store.save(&id) {
                        error!("Failed to save identity: {e}");
                    }
                    println!("\n==========================================");
                    println!("  NetNodus PC Online!");
                    println!("  Your Device ID : {}", id.formatted_id());
                    if !config.mac_address.is_empty() {
                        println!("  MAC Address    : {}", config.mac_address);
                    }
                    println!("==========================================\n");
                }
            }
        }
        msg_type::INCOMING_CONNECTION => {
            if let Some(payload) = env.payload {
                if let Ok(inc) = serde_json::from_value::<IncomingConnection>(payload) {
                    println!(
                        "\n[INCOMING] Device {} ({} / {}) wants to control this PC! Session: {}",
                        format_id(&inc.from_id),
                        inc.from_name,
                        inc.from_platform,
                        inc.session_id
                    );
                    println!("Type `accept` to start sharing screen & control, or `reject` to decline.");
                    *pending_session_id = Some(inc.session_id);
                }
            }
        }
        msg_type::CONNECT_RESPONSE => {
            if let Some(payload) = env.payload {
                if let Ok(resp) = serde_json::from_value::<ConnectResponse>(payload) {
                    if resp.accepted {
                        println!(
                            "[SESSION] Connection ACCEPTED! Session: {} — receiving live screen & ready for input.",
                            resp.session_id
                        );
                        *frames_received = 0;
                        *active_session = Some(ActiveSession::start_client(resp.session_id));
                    } else {
                        println!(
                            "[SESSION] Connection REJECTED ({}): {}",
                            resp.session_id, resp.reason
                        );
                    }
                }
            }
        }
        msg_type::SIGNAL => {
            if let Some(payload) = env.payload {
                if let Ok(sig) = serde_json::from_value::<SignalMessage>(payload) {
                    match sig.signal_type.as_str() {
                        "frame" => {
                            if let Ok(pkt) = serde_json::from_value::<FramePacket>(sig.data) {
                                *frames_received += 1;
                                if *frames_received == 1 || *frames_received % 30 == 0 {
                                    if let Ok(bytes) = BASE64.decode(&pkt.jpeg_b64) {
                                        let _ = fs::create_dir_all("data");
                                        let _ = fs::write("data/remote_latest.jpg", &bytes);
                                        println!(
                                            "[STREAM] Frame #{} received ({}x{}, {} KB) -> saved to data/remote_latest.jpg",
                                            *frames_received,
                                            pkt.width,
                                            pkt.height,
                                            bytes.len() / 1024
                                        );
                                    }
                                }
                            }
                        }
                        "input" => {
                            if let Some(sess) = active_session.as_ref() {
                                if sess.role == Role::Host {
                                    match serde_json::from_value::<InputEvent>(sig.data) {
                                        Ok(ev) => {
                                            if let Err(e) = sess.apply_input(ev) {
                                                warn!("Input injection failed: {e}");
                                            }
                                        }
                                        Err(e) => warn!("Invalid remote input payload: {e}"),
                                    }
                                }
                            }
                        }
                        "power" => {
                            if let Some(sess) = active_session.as_ref() {
                                if sess.role == Role::Host {
                                    match serde_json::from_value::<PowerCommand>(sig.data) {
                                        Ok(cmd) => {
                                            println!("[POWER] Executing remote {:?} command...", cmd.action);
                                            if let Err(e) = power::execute(cmd.action) {
                                                warn!("Power command failed: {e}");
                                            }
                                        }
                                        Err(e) => warn!("Invalid power command payload: {e}"),
                                    }
                                }
                            }
                        }
                        other => println!("[SIGNAL] session={} type={}", sig.session_id, other),
                    }
                }
            }
        }
        msg_type::DISCONNECT => {
            if let Some(payload) = env.payload {
                if let Ok(disc) = serde_json::from_value::<DisconnectMessage>(payload) {
                    println!("[SESSION] Disconnected ({}): {}", disc.session_id, disc.reason);
                    if let Some(mut sess) = active_session.take() {
                        sess.stop();
                    }
                }
            }
        }
        msg_type::LOCATION_RESPONSE => {
            if let Some(payload) = env.payload {
                if let Ok(loc) = serde_json::from_value::<LocationResponse>(payload) {
                    println!(
                        "[LOCATION] Device {} | online={} | lat={:.6}, lng={:.6} (±{:.0}m) | battery={}% | updated={}",
                        format_id(&loc.target_id),
                        loc.online,
                        loc.lat,
                        loc.lng,
                        loc.accuracy,
                        loc.battery,
                        loc.updated_at
                    );
                }
            }
        }
        msg_type::WOL_INFO => {
            if let Some(payload) = env.payload {
                if let Ok(info) = serde_json::from_value::<WolInfo>(payload) {
                    println!(
                        "[WOL] Device {} | MAC={} | online={}",
                        format_id(&info.target_id),
                        info.mac_address,
                        info.online
                    );
                    if !info.online {
                        match wol::wake_lan(&info.mac_address) {
                            Ok(()) => println!("[WOL] Magic Packet sent to {}!", info.mac_address),
                            Err(e) => println!("[WOL] Failed to send Magic Packet: {e}"),
                        }
                    }
                }
            }
        }
        msg_type::DEVICE_STATUS => {
            if let Some(payload) = env.payload {
                if let Ok(st) = serde_json::from_value::<DeviceStatusResponse>(payload) {
                    println!(
                        "[STATUS] Device {} ({} / {}) | online={} | MAC={} | last_seen={}",
                        format_id(&st.target_id),
                        st.device_name,
                        st.platform,
                        st.online,
                        st.mac_address,
                        st.last_seen_at
                    );
                }
            }
        }
        msg_type::PONG => println!("[PONG] Server is alive."),
        msg_type::ERROR => {
            if let Some(payload) = env.payload {
                if let Ok(err) = serde_json::from_value::<ErrorMessage>(payload) {
                    println!("[SERVER ERROR] {}: {}", err.code, err.message);
                }
            }
        }
        other => warn!("Unhandled message type: {other}"),
    }
}

fn handle_command(
    raw: &str,
    config: &AppConfig,
    client: &SignalingClient,
    pending_session_id: &mut Option<String>,
    active_session: &mut Option<ActiveSession>,
    frames_received: &mut u64,
) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    let mut parts = trimmed.splitn(2, ' ');
    let cmd = parts.next().unwrap_or_default();
    let arg = parts.next().unwrap_or_default().trim();

    match cmd {
        "connect" => {
            let target = normalize_id(arg);
            if target.is_empty() {
                println!("Usage: connect <9-digit-id>");
                return true;
            }
            if let Ok(env) = Envelope::new(
                msg_type::CONNECT_REQUEST,
                &ConnectRequest {
                    target_id: target,
                    password: String::new(),
                },
            ) {
                let _ = client.send(env);
                println!("[SESSION] Connection request sent...");
            }
        }
        "accept" => {
            let sid = (!arg.is_empty())
                .then(|| arg.to_string())
                .or_else(|| pending_session_id.take());
            if let Some(session_id) = sid {
                if let Ok(env) = Envelope::new(
                    msg_type::CONNECT_RESPONSE,
                    &ConnectResponse {
                        session_id: session_id.clone(),
                        accepted: true,
                        reason: String::new(),
                    },
                ) {
                    let _ = client.send(env);
                    let sender = client.sender();
                    *active_session = Some(ActiveSession::start_host(
                        session_id,
                        config.stream_fps,
                        config.jpeg_quality,
                        config.max_stream_width,
                        move |e| sender.send_frame(e),
                    ));
                    println!(
                        "[SESSION] Accepted! Streaming screen at {} FPS & accepting remote input.",
                        config.stream_fps
                    );
                }
            } else {
                println!("No pending incoming connection.");
            }
        }
        "reject" => {
            let sid = (!arg.is_empty())
                .then(|| arg.to_string())
                .or_else(|| pending_session_id.take());
            if let Some(session_id) = sid {
                if let Ok(env) = Envelope::new(
                    msg_type::CONNECT_RESPONSE,
                    &ConnectResponse {
                        session_id,
                        accepted: false,
                        reason: "rejected_by_user".into(),
                    },
                ) {
                    let _ = client.send(env);
                    println!("[SESSION] Rejected.");
                }
            } else {
                println!("No pending incoming connection.");
            }
        }
        "disconnect" => {
            if let Some(mut sess) = active_session.take() {
                let sid = sess.id.clone();
                sess.stop();
                *frames_received = 0;
                if let Ok(env) = Envelope::new(
                    msg_type::DISCONNECT,
                    &DisconnectMessage {
                        session_id: sid,
                        reason: "user_closed".into(),
                    },
                ) {
                    let _ = client.send(env);
                }
                println!("[SESSION] Disconnected.");
            } else {
                println!("No active session.");
            }
        }
        "send-text" => {
            if arg.is_empty() {
                println!("Usage: send-text <text to type on remote PC>");
                return true;
            }
            send_remote_input(
                active_session,
                client,
                InputEvent::TextInput {
                    text: arg.to_string(),
                },
            );
        }
        "send-click" => {
            send_remote_input(
                active_session,
                client,
                InputEvent::MouseClick {
                    button: MouseButton::Left,
                },
            );
        }
        "send-dblclick" => {
            send_remote_input(
                active_session,
                client,
                InputEvent::MouseDoubleClick {
                    button: MouseButton::Left,
                },
            );
        }
        "status" => {
            let target = normalize_id(arg);
            if target.is_empty() {
                println!("Usage: status <9-digit-id>");
                return true;
            }
            if let Ok(env) = Envelope::new(
                msg_type::DEVICE_STATUS_REQUEST,
                &DeviceStatusRequest { target_id: target },
            ) {
                let _ = client.send(env);
            }
        }
        "power" => {
            let Some(sess) = active_session.as_ref() else {
                println!("No active session. Connect to a PC first.");
                return true;
            };
            let action = match arg {
                "shutdown" => PowerAction::Shutdown,
                "restart" => PowerAction::Restart,
                "sleep" => PowerAction::Sleep,
                _ => {
                    println!("Usage: power <shutdown|restart|sleep>");
                    return true;
                }
            };
            if let Ok(data) = serde_json::to_value(&PowerCommand { action }) {
                let sig = SignalMessage {
                    session_id: sess.id.clone(),
                    signal_type: "power".to_string(),
                    data,
                };
                if let Ok(env) = Envelope::new(msg_type::SIGNAL, &sig) {
                    let _ = client.send(env);
                    println!("[POWER] Sent {:?} command to remote PC.", action);
                }
            }
        }
        "send-move" => {
            let coords: Vec<i32> = arg.split_whitespace().filter_map(|s| s.parse().ok()).collect();
            if coords.len() != 2 {
                println!("Usage: send-move <dx> <dy>");
                return true;
            }
            send_remote_input(
                active_session,
                client,
                InputEvent::MouseMoveRelative {
                    dx: coords[0],
                    dy: coords[1],
                },
            );
        }
        "screenshot" => {
            let path = if arg.is_empty() {
                "data/screenshot.jpg"
            } else {
                arg
            };
            let mut cap = capture::default_capturer(config.jpeg_quality, config.max_stream_width);
            match cap.capture_frame() {
                Ok(frame) => {
                    if let Some(parent) = Path::new(path).parent() {
                        if !parent.as_os_str().is_empty() {
                            let _ = fs::create_dir_all(parent);
                        }
                    }
                    match fs::write(path, &frame.jpeg_data) {
                        Ok(()) => println!(
                            "[CAPTURE] Saved {}x{} ({} KB) -> {}",
                            frame.width,
                            frame.height,
                            frame.jpeg_data.len() / 1024,
                            path
                        ),
                        Err(e) => println!("[CAPTURE] Write failed: {e}"),
                    }
                }
                Err(e) => println!("[CAPTURE] Failed: {e}"),
            }
        }
        "locate" => {
            let target = normalize_id(arg);
            if target.is_empty() {
                println!("Usage: locate <9-digit-id>");
                return true;
            }
            if let Ok(env) =
                Envelope::new(msg_type::LOCATION_REQUEST, &LocationRequest { target_id: target })
            {
                let _ = client.send(env);
            }
        }
        "wol" => {
            let target = normalize_id(arg);
            if target.is_empty() {
                println!("Usage: wol <9-digit-id>");
                return true;
            }
            if let Ok(env) =
                Envelope::new(msg_type::WOL_REQUEST, &WolRequest { target_id: target })
            {
                let _ = client.send(env);
            }
        }
        "ping" => {
            let _ = client.send(Envelope::empty(msg_type::PING));
        }
        "help" => print_help(),
        "quit" | "exit" => return false,
        _ => println!("Unknown command `{cmd}`. Type `help` for commands."),
    }
    true
}

fn send_remote_input(
    active_session: &Option<ActiveSession>,
    client: &SignalingClient,
    event: InputEvent,
) {
    let Some(sess) = active_session.as_ref() else {
        println!("No active session. Connect to a PC first.");
        return;
    };
    if let Ok(data) = serde_json::to_value(&event) {
        let sig = SignalMessage {
            session_id: sess.id.clone(),
            signal_type: "input".to_string(),
            data,
        };
        if let Ok(env) = Envelope::new(msg_type::SIGNAL, &sig) {
            let _ = client.send(env);
        }
    }
}

fn print_help() {
    println!("Commands:");
    println!("  connect <9-digit-id>  - Request remote access to another PC");
    println!("  accept / reject       - Accept (starts live stream & control) or reject incoming request");
    println!("  disconnect            - Close active remote session");
    println!("  send-text <text>      - Type Unicode/Cyrillic text on the remote PC");
    println!("  send-click            - Left-click on the remote PC");
    println!("  send-dblclick         - Double-click (open Chrome/Steam shortcuts) on remote PC");
    println!("  send-move <dx> <dy>   - Move mouse relatively on the remote PC");
    println!("  power <shutdown|restart|sleep> - Power off / restart / sleep connected PC");
    println!("  status <9-digit-id>   - Check if target PC is online (powered on) or offline");
    println!("  screenshot [file.jpg] - Capture local screen to JPEG to test capture subsystem");
    println!("  locate <9-digit-id>   - Request last known GPS location of a device");
    println!("  wol <9-digit-id>      - Fetch MAC & send Wake-on-LAN Magic Packet");
    println!("  ping / quit           - Heartbeat / Exit");
}
