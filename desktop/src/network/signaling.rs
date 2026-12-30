use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tracing::{error, warn};

use crate::error::AppError;
use crate::network::protocol::Envelope;

/// Cloneable handle for sending envelopes from background tasks (e.g., video streamer).
#[derive(Clone)]
pub struct SignalingSender {
    outbound_tx: mpsc::UnboundedSender<Envelope>,
}

impl SignalingSender {
    pub fn send(&self, env: Envelope) -> Result<(), AppError> {
        self.outbound_tx
            .send(env)
            .map_err(|_| AppError::Network("signaling connection closed".into()))
    }
}

/// Async WebSocket signaling client speaking the NetNodus v1 protocol.
pub struct SignalingClient {
    outbound_tx: mpsc::UnboundedSender<Envelope>,
    inbound_rx: mpsc::UnboundedReceiver<Envelope>,
}

impl SignalingClient {
    pub async fn connect(url: &str) -> Result<Self, AppError> {
        let (ws_stream, _) = connect_async(url)
            .await
            .map_err(|e| AppError::Network(format!("connect to {url}: {e}")))?;

        let (mut write, mut read) = ws_stream.split();
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<Envelope>();
        let (inbound_tx, inbound_rx) = mpsc::unbounded_channel::<Envelope>();

        tokio::spawn(async move {
            while let Some(env) = outbound_rx.recv().await {
                match serde_json::to_string(&env) {
                    Ok(json) => {
                        if let Err(e) = write.send(Message::Text(json)).await {
                            error!("ws send error: {e}");
                            break;
                        }
                    }
                    Err(e) => warn!("serialize envelope error: {e}"),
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
            outbound_tx,
            inbound_rx,
        })
    }

    pub fn sender(&self) -> SignalingSender {
        SignalingSender {
            outbound_tx: self.outbound_tx.clone(),
        }
    }

    pub fn send(&self, env: Envelope) -> Result<(), AppError> {
        self.outbound_tx
            .send(env)
            .map_err(|_| AppError::Network("signaling connection closed".into()))
    }

    pub async fn recv(&mut self) -> Option<Envelope> {
        self.inbound_rx.recv().await
    }
}
