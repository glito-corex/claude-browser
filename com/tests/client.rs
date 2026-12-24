//! Tests du client face à un faux serveur CDP (aucun navigateur requis).

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use nav_com::{CdpClient, CdpError};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

type Server = WebSocketStream<TcpStream>;

async fn pair() -> (CdpClient, Server) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let accept = async {
        let (stream, _) = listener.accept().await.unwrap();
        tokio_tungstenite::accept_async(stream).await.unwrap()
    };
    let (client, server) = tokio::join!(CdpClient::connect(&url), accept);
    (client.unwrap(), server)
}

async fn read(server: &mut Server) -> Value {
    let message = server.next().await.unwrap().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}

async fn send(server: &mut Server, value: Value) {
    server.send(Message::text(value.to_string())).await.unwrap();
}

#[tokio::test]
async fn concurrent_calls_get_their_own_reply() {
    let (client, mut server) = pair().await;
    let fake = async {
        let first = read(&mut server).await;
        let second = read(&mut server).await;
        // Réponses dans l'ordre inverse.
        for request in [second, first] {
            let reply = json!({"id": request["id"], "result": {"echo": request["method"]}});
            send(&mut server, reply).await;
        }
    };
    let (a, b, ()) = tokio::join!(
        client.call(None, "A.a", json!({})),
        client.call(Some("s1"), "B.b", json!({})),
        fake
    );
    assert_eq!(a.unwrap()["echo"], "A.a");
    assert_eq!(b.unwrap()["echo"], "B.b");
}

#[tokio::test]
async fn protocol_errors_and_events_are_reported() {
    let (client, mut server) = pair().await;
    let mut events = client.subscribe().unwrap();
    let fake = async {
        let request = read(&mut server).await;
        assert_eq!(request["sessionId"], "s1");
        let event = json!({"method": "Page.loadEventFired", "sessionId": "s1", "params": {}});
        send(&mut server, event).await;
        let error = json!({"code": -32601, "message": "nope"});
        send(&mut server, json!({"id": request["id"], "error": error})).await;
    };
    let (result, ()) = tokio::join!(client.call(Some("s1"), "X.y", json!({})), fake);
    assert!(matches!(
        result,
        Err(CdpError::Protocol { code: -32601, .. })
    ));
    let event = events.recv().await.unwrap();
    assert_eq!(event.method, "Page.loadEventFired");
    assert_eq!(event.session_id.as_deref(), Some("s1"));
}

#[tokio::test]
async fn silent_server_causes_timeout() {
    let (client, _server) = pair().await;
    let result = client
        .call_with_timeout(None, "A.a", json!({}), Duration::from_millis(50))
        .await;
    assert!(matches!(result, Err(CdpError::Timeout { .. })));
}

#[tokio::test]
async fn disconnection_fails_pending_and_later_calls() {
    let (client, mut server) = pair().await;
    let mut events = client.subscribe().unwrap();
    let fake = async move {
        read(&mut server).await;
        drop(server);
    };
    let (pending, ()) = tokio::join!(client.call(None, "A.a", json!({})), fake);
    assert!(matches!(pending, Err(CdpError::Disconnected)));
    client.closed().await;
    assert!(client.is_closed());
    assert!(events.recv().await.is_err());
    let later = client.call(None, "A.a", json!({})).await;
    assert!(matches!(later, Err(CdpError::Disconnected)));
}
