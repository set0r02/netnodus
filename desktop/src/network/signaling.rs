use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tracing::{error, warn};

use crate::error::AppError;
use crate::network::protocol::Envelope;

/// Cloneable handle for sending envelopes from background tasks.
/// Control/input messages go through `priority_tx` (never dropped);
/// video frames go through `latest_frame_tx` (latest-frame-only, zero bufferbloat).
#[derive(Clone)]
pub struct SignalingSender {
    priority_tx: mpsc::UnboundedSender<Envelope>,
    latest_frame_tx: watch::Sender<Option<Envelope>>,
}

impl SignalingSender {
    pub fn send(&self, env: Envelope) -> Result<(), AppError> {
        self.priority_tx
            .send(env)
            .map_err(|_| AppError::Network("signaling connection closed".into()))
    }

    /// Replaces any unsent video frame with this fresher frame so the network never backs up.
    pub fn send_frame(&self, env: Envelope) -> Result<(), AppError> {
        if self.priority_tx.is_closed() {
            return Err(AppError::Network("signaling connection closed".into()));
        }
        let _ = self.latest_frame_tx.send(Some(env));
        Ok(())
    }
}

/// Async WebSocket signaling client speaking the NetNodus v1 protocol.
pub struct SignalingClient {
    priority_tx: mpsc::UnboundedSender<Envelope>,
    latest_frame_tx: watch::Sender<Option<Envelope>>,
    inbound_rx: mpsc::UnboundedReceiver<Envelope>,
}

impl SignalingClient {
    pub async fn connect(url: &str) -> Result<Self, AppError> {
        let (ws_stream, _) = connect_async(url)
            .await
            .map_err(|e| AppError::Network(format!("connect to {url}: {e}")))?;

        let (mut write, mut read) = ws_stream.split();
        let (priority_tx, mut priority_rx) = mpsc::unbounded_channel::<Envelope>();
        let (latest_frame_tx, mut latest_frame_rx) = watch::channel::<Option<Envelope>>(None);
        let (inbound_tx, inbound_rx) = mpsc::unbounded_channel::<Envelope>();

        tokio::spawn(async move {
            loop {
                // Always prioritize input/control messages over video frames.
                if let Ok(env) = priority_rx.try_recv() {
                    if !write_envelope(&mut write, &env).await {
                        break;
                    }
                    continue;
                }

                tokio::select! {
                    biased;
                    maybe_env = priority_rx.recv() => {
                        match maybe_env {
                            Some(env) => {
                                if !write_envelope(&mut write, &env).await {
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                    changed = latest_frame_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let frame_opt = latest_frame_rx.borrow_and_update().clone();
                        if let Some(frame_env) = frame_opt {
                            if !write_envelope(&mut write, &frame_env).await {
                                break;
                            }
                        }
                    }
                }
            }
        });

        tokio::spawn(async move {
            while let Some(frame) = read.next().await {
                match frame {
                    Ok(Message::Text(text)) => match serde_json::from_str::<Envelope>(&text) {
                        Ok(env) => {
                            if inbound_tx.send(env).is_err() {
                                break;
                            }
                        }
                        Err(e) => warn!("invalid JSON from server: {e}"),
                    },
                    Ok(Message::Close(_)) => break,
                    Ok(_) => {}
                    Err(e) => {
                        error!("ws read error: {e}");
                        break;
                    }
                }
            }
        });

        Ok(Self {
            priority_tx,
            latest_frame_tx,
            inbound_rx,
        })
    }

    pub fn sender(&self) -> SignalingSender {
        SignalingSender {
            priority_tx: self.priority_tx.clone(),
            latest_frame_tx: self.latest_frame_tx.clone(),
        }
    }

    pub fn send(&self, env: Envelope) -> Result<(), AppError> {
        self.priority_tx
            .send(env)
            .map_err(|_| AppError::Network("signaling connection closed".into()))
    }

    pub async fn recv(&mut self) -> Option<Envelope> {
        self.inbound_rx.recv().await
    }
}

async fn write_envelope<S>(write: &mut S, env: &Envelope) -> bool
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    match serde_json::to_string(env) {
        Ok(json) => {
            if let Err(e) = write.send(Message::Text(json)).await {
                error!("ws send error: {e}");
                return false;
            }
            true
        }
        Err(e) => {
            warn!("serialize envelope error: {e}");
            true
        }
    }
}
