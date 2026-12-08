//! The line to the Jam server: one WebSocket, run on the Spotify runtime's threads. Messages to
//! send go in a channel; what arrives comes out of another, read by the app.

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::protocol::{Receive, Send};

/// What the line reports.
#[derive(Debug)]
pub enum Event {
    Message(Box<Receive>),
    /// The line is down; the reason, for the log and the panel.
    Closed(String),
}

/// The sending end; dropping it closes the line.
pub struct Line {
    out: mpsc::UnboundedSender<Send>,
}

impl Line {
    pub fn send(&self, message: Send) {
        let _ = self.out.send(message);
    }
}

/// Asks the server for a new jam and returns its code. Blocking: call it in the background.
pub fn create(server: &str) -> anyhow::Result<String> {
    #[derive(serde::Deserialize)]
    struct Created {
        code: String,
    }
    let created: Created = ureq::post(&format!("{server}/jam"))
        .send_empty()?
        .body_mut()
        .read_json()?;
    Ok(created.code)
}

/// Opens the line to jam `code`.
pub fn connect(server: &str, code: &str) -> (Line, mpsc::UnboundedReceiver<Event>) {
    let (out, mut outbox) = mpsc::unbounded_channel::<Send>();
    let (inbox, events) = mpsc::unbounded_channel::<Event>();
    let url = format!("{}/jam/{code}/ws", server.replacen("http", "ws", 1));
    crate::spotify::core::runtime().spawn(async move {
        let (socket, _) = match tokio_tungstenite::connect_async(url.as_str()).await {
            Ok(open) => open,
            Err(error) => {
                let _ = inbox.send(Event::Closed(error.to_string()));
                return;
            }
        };
        let (mut write, mut read) = socket.split();
        let why = loop {
            tokio::select! {
                message = outbox.recv() => {
                    let Some(message) = message else {
                        let _ = write.send(Message::Close(None)).await;
                        break "closed here".to_owned();
                    };
                    let text = serde_json::to_string(&message).unwrap_or_default();
                    if let Err(error) = write.send(Message::text(text)).await {
                        break error.to_string();
                    }
                }
                incoming = read.next() => match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<Receive>(&text) {
                            Ok(message) => {
                                if inbox.send(Event::Message(Box::new(message))).is_err() {
                                    break "app gone".to_owned();
                                }
                            }
                            Err(error) => log::warn!("jam: unreadable message: {error}"),
                        }
                    }
                    Some(Ok(Message::Close(frame))) => {
                        break frame.map(|f| f.reason.to_string()).unwrap_or_default();
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => break error.to_string(),
                    None => break "closed".to_owned(),
                }
            }
        };
        let _ = inbox.send(Event::Closed(why));
    });
    (Line { out }, events)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the real server (or `LUMIFI_JAM_SERVER`): `cargo test -p lumifi live_server --
    /// --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn live_server() {
        let server = crate::jam::server();
        let code = create(&server).expect("create");
        let (line, mut events) = connect(&server, &code);
        line.send(Send::Hello {
            name: "Test".into(),
            service: "spotify".into(),
        });
        let first = crate::spotify::core::runtime().block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(15), events.recv()).await
        });
        match first.expect("no answer in time") {
            Some(Event::Message(message)) => {
                assert!(matches!(*message, Receive::Welcome { .. }), "{message:?}")
            }
            other => panic!("{other:?}"),
        }
        line.send(Send::Leave);
    }
}
