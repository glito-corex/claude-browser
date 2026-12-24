use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

/// Délai appliqué par `call`. `call_with_timeout` permet d'en choisir un autre.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Les captures pleine page sont volumineuses : on relève la limite par défaut.
const MAX_MESSAGE: usize = 256 * 1024 * 1024;
/// Un abonné en retard de plus de N événements reçoit `RecvError::Lagged`.
const EVENT_BUFFER: usize = 1024;

#[derive(Debug, thiserror::Error)]
pub enum CdpError {
    #[error("connexion CDP impossible : {0}")]
    Connect(String),
    #[error("connexion CDP fermée")]
    Disconnected,
    #[error("délai dépassé pour {method}")]
    Timeout { method: String },
    #[error("{method} a échoué ({code}) : {message}")]
    Protocol {
        method: String,
        code: i64,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct CdpEvent {
    pub method: String,
    pub session_id: Option<String>,
    pub params: Value,
}

type Reply = Result<Value, (i64, String)>;

/// `None` signifie que la connexion est fermée. Regrouper l'état sous un seul
/// verrou évite qu'un appel s'enregistre juste après la fermeture et attende
/// pour rien.
struct State {
    pending: HashMap<u64, oneshot::Sender<Reply>>,
    events: broadcast::Sender<CdpEvent>,
}

struct Shared {
    state: Mutex<Option<State>>,
    closed: watch::Sender<bool>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Option<State>> {
        // Aucune section critique ne peut paniquer ; on ignore l'empoisonnement.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fait échouer tous les appels en attente et termine les abonnements.
    fn close(&self) {
        self.lock().take();
        self.closed.send_replace(true);
    }

    fn dispatch(&self, text: &str) {
        let Ok(mut msg) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let mut guard = self.lock();
        let Some(state) = guard.as_mut() else { return };

        if let Some(id) = msg["id"].as_u64() {
            let Some(tx) = state.pending.remove(&id) else {
                return; // appel abandonné entre-temps
            };
            let reply = match msg.get("error") {
                Some(e) => Err((
                    e["code"].as_i64().unwrap_or(0),
                    e["message"]
                        .as_str()
                        .unwrap_or("erreur inconnue")
                        .to_owned(),
                )),
                None => Ok(msg["result"].take()),
            };
            let _ = tx.send(reply);
        } else if let Some(method) = msg["method"].as_str() {
            let event = CdpEvent {
                method: method.to_owned(),
                session_id: msg["sessionId"].as_str().map(str::to_owned),
                params: msg["params"].take(),
            };
            let _ = state.events.send(event); // sans abonné : ignoré
        }
    }
}

/// Retire l'entrée en attente même si le futur de l'appel est abandonné.
struct PendingGuard<'a> {
    shared: &'a Shared,
    id: u64,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        if let Some(state) = self.shared.lock().as_mut() {
            state.pending.remove(&self.id);
        }
    }
}

/// Client CDP. Clonable à faible coût ; les appels simultanés sont permis.
#[derive(Clone)]
pub struct CdpClient {
    shared: Arc<Shared>,
    outgoing: mpsc::UnboundedSender<Message>,
    next_id: Arc<AtomicU64>,
}

impl CdpClient {
    pub async fn connect(url: &str) -> Result<Self, CdpError> {
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let (socket, _) = tokio_tungstenite::connect_async_with_config(url, Some(config), false)
            .await
            .map_err(|e| CdpError::Connect(e.to_string()))?;
        let (mut sink, mut stream) = socket.split();

        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let shared = Arc::new(Shared {
            state: Mutex::new(Some(State {
                pending: HashMap::new(),
                events,
            })),
            closed: watch::channel(false).0,
        });
        let (outgoing, mut queue) = mpsc::unbounded_channel::<Message>();

        let writer_shared = shared.clone();
        tokio::spawn(async move {
            let mut closed = writer_shared.closed.subscribe();
            loop {
                tokio::select! {
                    // Le bloc async libère la garde de `wait_for` avant tout `await`.
                    _ = async { let _ = closed.wait_for(|c| *c).await; } => break,
                    next = queue.recv() => {
                        // `None` : tous les clients ont été détruits.
                        let Some(message) = next else { break };
                        if sink.send(message).await.is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = sink.close().await;
            writer_shared.close();
        });

        let reader_shared = shared.clone();
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                if let Message::Text(text) = message {
                    reader_shared.dispatch(&text);
                }
            }
            reader_shared.close();
        });

        Ok(Self {
            shared,
            outgoing,
            next_id: Arc::new(AtomicU64::new(1)),
        })
    }

    pub async fn call(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, CdpError> {
        self.call_with_timeout(session_id, method, params, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn call_with_timeout(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, CdpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut request = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session_id {
            request["sessionId"] = json!(session);
        }

        let (tx, rx) = oneshot::channel();
        match self.shared.lock().as_mut() {
            Some(state) => state.pending.insert(id, tx),
            None => return Err(CdpError::Disconnected),
        };
        let _guard = PendingGuard {
            shared: &self.shared,
            id,
        };

        self.outgoing
            .send(Message::text(request.to_string()))
            .map_err(|_| CdpError::Disconnected)?;

        match tokio::time::timeout(timeout, rx).await {
            Err(_) => Err(CdpError::Timeout {
                method: method.to_owned(),
            }),
            Ok(Err(_)) => Err(CdpError::Disconnected),
            Ok(Ok(Err((code, message)))) => Err(CdpError::Protocol {
                method: method.to_owned(),
                code,
                message,
            }),
            Ok(Ok(Ok(result))) => Ok(result),
        }
    }

    /// Flux des événements CDP à partir de maintenant.
    pub fn subscribe(&self) -> Result<broadcast::Receiver<CdpEvent>, CdpError> {
        match self.shared.lock().as_ref() {
            Some(state) => Ok(state.events.subscribe()),
            None => Err(CdpError::Disconnected),
        }
    }

    pub fn is_closed(&self) -> bool {
        *self.shared.closed.borrow()
    }

    /// Se termine quand la connexion est perdue.
    pub async fn closed(&self) {
        let mut rx = self.shared.closed.subscribe();
        let _ = rx.wait_for(|c| *c).await;
    }
}
