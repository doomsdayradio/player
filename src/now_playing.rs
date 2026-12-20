use eframe::egui;
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

const STATUS_URL: &str = "https://stream.doomsday.radio/status-json.xsl";
const REFRESH_INTERVAL: Duration = Duration::from_secs(15);
const MAX_STATUS_BYTES: usize = 64 * 1024;

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub message: Option<String>,
    pub error: Option<String>,
}

pub struct NowPlaying {
    snapshot: Arc<Mutex<Snapshot>>,
    cancelled: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
}

impl NowPlaying {
    pub fn new(context: egui::Context) -> Self {
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_snapshot = snapshot.clone();
        let worker_cancelled = cancelled.clone();
        let worker = thread::spawn(move || {
            let result = receive(&worker_snapshot, &worker_cancelled, &context);
            if let Err(error) = result {
                worker_snapshot.lock().unwrap().error = Some(error);
                context.request_repaint();
            }
        });
        Self {
            snapshot,
            cancelled,
            worker,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap().clone()
    }
}

impl Drop for NowPlaying {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.worker.thread().unpark();
    }
}

fn is_live(source: &Value) -> bool {
    // Icecast meldet hinter dem Proxy eine interne URL. Nur der Mountpoint zählt.
    source["listenurl"]
        .as_str()
        .and_then(|url| reqwest::Url::parse(url).ok())
        .is_some_and(|url| url.path() == "/live")
}

fn parse_title(data: &[u8]) -> Result<Option<String>, String> {
    let status: Value =
        serde_json::from_slice(data).map_err(|_| "Ungültiger Icecast-Status".to_string())?;
    let source = match &status["icestats"]["source"] {
        Value::Array(sources) => sources.iter().find(|source| is_live(source)),
        source if is_live(source) => Some(source),
        _ => None,
    }
    .ok_or("Icecast meldet keinen Live-Stream")?;

    fn text(value: &Value) -> Option<&str> {
        value.as_str().map(str::trim).filter(|s| !s.is_empty())
    }

    let artist = text(&source["artist"]);
    let title = text(&source["title"]);
    match (artist, title) {
        (Some(artist), Some(title)) if !title.starts_with(&format!("{artist} - ")) => {
            Ok(Some(format!("{artist} - {title}")))
        }
        _ => Ok(title
            .or_else(|| text(&source["display-title"]))
            .or_else(|| text(&source["metadata"]["x_icy_title"]))
            .or(artist)
            .map(str::to_owned)),
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .user_agent(concat!("DoomsdayRadio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "Titelabfrage konnte nicht gestartet werden".to_string())
}

async fn fetch_title(client: &reqwest::Client) -> Result<Option<String>, String> {
    let mut response = client
        .get(STATUS_URL)
        .send()
        .await
        .map_err(|_| "Titelserver nicht erreichbar".to_string())?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!("Titelserver: HTTP {}", response.status().as_u16()));
    }
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Titelabfrage unterbrochen".to_string())?
    {
        if data.len() + chunk.len() > MAX_STATUS_BYTES {
            return Err("Icecast-Status ist zu groß".into());
        }
        data.extend_from_slice(&chunk);
    }
    parse_title(&data)
}

fn receive(
    snapshot: &Mutex<Snapshot>,
    flag: &AtomicBool,
    context: &egui::Context,
) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Titelabfrage konnte nicht gestartet werden".to_string())?;
    let client = client()?;
    while !flag.load(Ordering::Relaxed) {
        let next = match runtime.block_on(fetch_title(&client)) {
            Ok(message) => Snapshot {
                message,
                error: None,
            },
            Err(error) => Snapshot {
                message: None,
                error: Some(error),
            },
        };
        if flag.load(Ordering::Relaxed) {
            break;
        }
        let changed = {
            let mut current = snapshot.lock().unwrap();
            let changed = *current != next;
            *current = next;
            changed
        };
        if changed {
            context.request_repaint();
        }
        thread::park_timeout(REFRESH_INTERVAL);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_live_mount_instead_of_first_source_or_playlist_history() {
        let data = br#"{"icestats":{"source":[
            {"listenurl":"https://example.org/other","title":"Falscher Stream"},
            {"listenurl":"http://icecast:8000/live","title":" Signal | 42 ",
             "playlist":{"trackList":[{"title":"Alter Titel"}]}}
        ]}}"#;
        assert_eq!(parse_title(data).unwrap().as_deref(), Some("Signal | 42"));
    }

    #[test]
    fn combines_artist_and_title_only_once() {
        for title in ["Nächster Titel", "Käthe - Nächster Titel"] {
            let status = serde_json::json!({"icestats":{"source":{
                "listenurl":"http://icecast:8000/live", "artist":" Käthe ", "title": title
            }}});
            assert_eq!(
                parse_title(status.to_string().as_bytes())
                    .unwrap()
                    .as_deref(),
                Some("Käthe - Nächster Titel")
            );
        }
    }

    #[test]
    fn handles_missing_title_metadata() {
        let data = br#"{"icestats":{"source":{"listenurl":"http://icecast:8000/live","title":" ","display-title":" Signal "}}}"#;
        assert_eq!(parse_title(data).unwrap().as_deref(), Some("Signal"));
        let data = br#"{"icestats":{"source":{"listenurl":"http://icecast:8000/live","metadata":{"x_icy_title":"Funk"}}}}"#;
        assert_eq!(parse_title(data).unwrap().as_deref(), Some("Funk"));
        let data = br#"{"icestats":{"source":{"listenurl":"https://example.org/live"}}}"#;
        assert_eq!(parse_title(data).unwrap(), None);
    }

    #[test]
    fn rejects_invalid_status_or_missing_live_mount() {
        for data in [
            "kein JSON",
            r#"{"icestats":{}}"#,
            r#"{"icestats":{"source":[]}}"#,
            r#"{"icestats":{"source":{"title":"Unbekannte Quelle"}}}"#,
            r#"{"icestats":{"source":{"listenurl":"https://example.org/live-alt","title":"Alt"}}}"#,
        ] {
            assert!(parse_title(data.as_bytes()).is_err());
        }
    }

    #[test]
    #[ignore = "Benötigt den öffentlichen Icecast-Status"]
    fn live_icecast_status_is_readable() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let title = runtime.block_on(fetch_title(&client().unwrap())).unwrap();
        println!("Aktueller Titel: {title:?}");
    }
}
