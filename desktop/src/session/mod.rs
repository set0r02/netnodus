use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tracing::{info, warn};

use crate::capture;
use crate::error::AppError;
use crate::input::{self, Injector, InputEvent};
use crate::network::protocol::{msg_type, Envelope, SignalMessage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Host,
    Client,
}

/// Wire payload carried inside `signal` with `signal_type = "frame"`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FramePacket {
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
    pub jpeg_b64: String,
}

/// Active remote-access session state (Host streams screen + accepts input; Client views + sends input).
pub struct ActiveSession {
    pub id: String,
    pub role: Role,
    stop_tx: Option<watch::Sender<bool>>,
    injector: Option<Arc<Mutex<Box<dyn Injector>>>>,
}

impl ActiveSession {
    /// Starts a live Host session: captures desktop JPEG frames at `fps` and relays them via `send_fn`.
    pub fn start_host<F>(
        session_id: String,
        fps: u8,
        jpeg_quality: u8,
        send_fn: F,
    ) -> Self
    where
        F: Fn(Envelope) -> Result<(), AppError> + Send + Sync + 'static,
    {
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let sid = session_id.clone();
        let interval = Duration::from_millis(1000 / u64::from(fps.max(1)));

        tokio::spawn(async move {
            let capturer = Arc::new(Mutex::new(capture::default_capturer(jpeg_quality)));
            let mut ticker = tokio::time::interval(interval);
            info!("Host stream started for session {sid} ({fps} FPS, quality {jpeg_quality})");

            loop {
                tokio::select! {
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        let cap_ref = Arc::clone(&capturer);
                        let frame_res = tokio::task::spawn_blocking(move || {
                            let mut guard = cap_ref.lock().map_err(|_| AppError::Capture("capturer lock poisoned".into()))?;
                            guard.capture_frame()
                        }).await;

                        match frame_res {
                            Ok(Ok(frame)) => {
                                let pkt = FramePacket {
                                    width: frame.width,
                                    height: frame.height,
                                    timestamp_ms: frame.timestamp_ms,
                                    jpeg_b64: BASE64.encode(&frame.jpeg_data),
                                };
                                if let Ok(data) = serde_json::to_value(&pkt) {
                                    let sig = SignalMessage {
                                        session_id: sid.clone(),
                                        signal_type: "frame".to_string(),
                                        data,
                                    };
                                    if let Ok(env) = Envelope::new(msg_type::SIGNAL, &sig) {
                                        if let Err(e) = send_fn(env) {
                                            warn!("Stopping host stream ({sid}): {e}");
                                            break;
                                        }
                                    }
                                }
                            }
                            Ok(Err(e)) => warn!("Capture error ({sid}): {e}"),
                            Err(e) => warn!("Capture task join error ({sid}): {e}"),
                        }
                    }
                }
            }
            info!("Host stream stopped for session {sid}");
        });

        Self {
            id: session_id,
            role: Role::Host,
            stop_tx: Some(stop_tx),
            injector: Some(Arc::new(Mutex::new(input::default_injector()))),
        }
    }

    /// Creates a live Client session (receives frames, sends input).
    pub fn start_client(session_id: String) -> Self {
        Self {
            id: session_id,
            role: Role::Client,
            stop_tx: None,
            injector: None,
        }
    }

    /// Injects a remote InputEvent on the Host PC.
    pub fn apply_input(&self, event: InputEvent) -> Result<(), AppError> {
        let Some(ref inj) = self.injector else {
            return Err(AppError::Input("session is not in Host role".into()));
        };
        let mut guard = inj
            .lock()
            .map_err(|_| AppError::Input("injector lock poisoned".into()))?;
        guard.inject(event)
    }

    /// Stops background streaming cleanly.
    pub fn stop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(true);
        }
    }
}

impl Drop for ActiveSession {
    fn drop(&mut self) {
        self.stop();
    }
}
