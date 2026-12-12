//! MPRIS (D-Bus) integration so KDE's media applet, global media keys and
//! tools like playerctl can see and control the player. Linux only; other
//! platforms compile to a no-op stub.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Stop,
    PlayPause,
    SetVolume(f64),
}

#[cfg(target_os = "linux")]
mod imp {
    use super::Command;
    use eframe::egui;
    use std::collections::HashMap;
    use std::collections::HashSet;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use zbus::zvariant::Value;

    pub const SERVICE_NAME: &str = "org.mpris.MediaPlayer2.doomsday_radio";
    const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
    const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
    const POLL_INTERVAL: Duration = Duration::from_millis(200);

    #[derive(Clone, PartialEq)]
    struct Shared {
        playing: bool,
        want_play: bool,
        volume: f64,
        title: Option<String>,
    }

    impl Default for Shared {
        fn default() -> Self {
            Self {
                playing: false,
                want_play: false,
                volume: 0.65,
                title: None,
            }
        }
    }

    pub fn playback_status(playing: bool, want_play: bool) -> &'static str {
        if playing {
            "Playing"
        } else if want_play {
            "Paused"
        } else {
            "Stopped"
        }
    }

    pub fn split_artist(title: &str) -> (String, Option<String>) {
        match title.split_once(" - ") {
            Some((artist, song)) if !artist.trim().is_empty() && !song.trim().is_empty() => {
                (title.to_owned(), Some(artist.trim().to_owned()))
            }
            _ => (title.to_owned(), None),
        }
    }

    pub fn build_metadata(title: Option<&str>) -> HashMap<&'static str, Value<'static>> {
        let mut metadata: HashMap<&'static str, Value<'static>> = HashMap::new();
        metadata.insert("xesam:url", Value::from(crate::audio::STREAM_URL));
        if let Some(title) = title {
            let (full, artist) = split_artist(title);
            metadata.insert("xesam:title", Value::from(full));
            if let Some(artist) = artist {
                metadata.insert("xesam:artist", Value::from(artist));
            }
        }
        metadata
    }

    #[derive(PartialEq)]
    struct Diff {
        status: &'static str,
        volume: f64,
        title: Option<String>,
    }

    fn snapshot_of(shared: &Shared) -> Diff {
        Diff {
            status: playback_status(shared.playing, shared.want_play),
            volume: shared.volume,
            title: shared.title.clone(),
        }
    }

    pub struct Mpris {
        shared: Arc<Mutex<Shared>>,
        commands: Receiver<Command>,
    }

    impl Mpris {
        pub fn spawn(egui_context: egui::Context) -> Self {
            let shared = Arc::new(Mutex::new(Shared::default()));
            let (sender, commands) = channel();
            let thread_shared = shared.clone();
            std::thread::Builder::new()
                .name("mpris".into())
                .spawn(move || {
                    if let Err(error) = async_io::block_on(run(thread_shared, sender, egui_context))
                    {
                        eprintln!("MPRIS unavailable: {error}");
                    }
                })
                .ok();
            Self { shared, commands }
        }

        /// Publish the current UI state; property change signals are emitted
        /// by the service thread when the content actually differs.
        pub fn sync(&self, playing: bool, want_play: bool, volume: f64, title: Option<String>) {
            let mut shared = self.shared.lock().unwrap();
            if shared.playing != playing
                || shared.want_play != want_play
                || shared.title != title
                || (shared.volume - volume).abs() > 0.004
            {
                *shared = Shared {
                    playing,
                    want_play,
                    volume,
                    title,
                };
            }
        }

        pub fn drain(&self) -> Vec<Command> {
            commands(&self.commands)
        }
    }

    fn commands(receiver: &Receiver<Command>) -> Vec<Command> {
        let mut collected = Vec::new();
        while let Ok(command) = receiver.try_recv() {
            collected.push(command);
        }
        collected
    }

    struct Root {
        egui_context: egui::Context,
    }

    #[zbus::interface(name = "org.mpris.MediaPlayer2")]
    impl Root {
        #[zbus(property)]
        fn can_quit(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn fullscreen(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_fullscreen(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_raise(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_hide(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn has_track_list(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn identity(&self) -> &'static str {
            "Doomsday Radio"
        }
        #[zbus(property)]
        fn desktop_entry(&self) -> &'static str {
            "doomsday-radio"
        }
        #[zbus(property)]
        fn supported_uri_schemes(&self) -> Vec<&'static str> {
            vec!["https"]
        }
        #[zbus(property)]
        fn supported_mime_types(&self) -> Vec<&'static str> {
            vec!["audio/mpeg"]
        }

        #[zbus(name = "Raise")]
        fn raise(&self) {
            self.egui_context
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
            self.egui_context
                .send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ));
        }

        #[zbus(name = "Quit")]
        fn quit(&self) {
            self.egui_context
                .send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    struct Player {
        shared: Arc<Mutex<Shared>>,
        sender: Sender<Command>,
        egui_context: egui::Context,
    }

    impl Player {
        fn send(&self, command: Command) {
            self.sender.send(command).ok();
            self.egui_context.request_repaint();
        }
    }

    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Player {
        #[zbus(name = "Play")]
        fn play(&self) {
            self.send(Command::Play);
        }
        #[zbus(name = "Pause")]
        fn pause(&self) {
            self.send(Command::Pause);
        }
        #[zbus(name = "Stop")]
        fn stop(&self) {
            self.send(Command::Stop);
        }
        #[zbus(name = "PlayPause")]
        fn play_pause(&self) {
            self.send(Command::PlayPause);
        }
        #[zbus(name = "Next")]
        fn next(&self) {}
        #[zbus(name = "Previous")]
        fn previous(&self) {}
        #[zbus(name = "Seek")]
        fn seek(&self, _offset_us: i64) {}
        #[zbus(name = "SetPosition")]
        fn set_position(&self, _track: zbus::zvariant::ObjectPath<'_>, _position_us: i64) {}
        #[zbus(name = "GetPosition")]
        fn get_position(&self) -> i64 {
            0
        }

        #[zbus(property)]
        fn playback_status(&self) -> &'static str {
            let shared = self.shared.lock().unwrap();
            playback_status(shared.playing, shared.want_play)
        }
        #[zbus(property)]
        fn loop_(&self) -> &'static str {
            "None"
        }
        #[zbus(property)]
        fn shuffle(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn minimum_rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn maximum_rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn metadata(&self) -> HashMap<&'static str, Value<'static>> {
            let shared = self.shared.lock().unwrap();
            build_metadata(shared.title.as_deref())
        }
        #[zbus(property)]
        fn volume(&self) -> f64 {
            self.shared.lock().unwrap().volume
        }
        #[zbus(property)]
        fn set_volume(&mut self, value: f64) {
            let value = value.clamp(0.0, 1.0);
            self.shared.lock().unwrap().volume = value;
            self.send(Command::SetVolume(value));
        }
        #[zbus(property)]
        fn can_go_next(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_go_previous(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_seek(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_control(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_play(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_pause(&self) -> bool {
            true
        }
    }

    fn changed_properties(
        previous: &Diff,
        current: &Diff,
    ) -> HashMap<&'static str, Value<'static>> {
        let mut changed: HashMap<&'static str, Value<'static>> = HashMap::new();
        if previous.status != current.status {
            changed.insert("PlaybackStatus", Value::from(current.status));
        }
        if (previous.volume - current.volume).abs() > 0.004 {
            changed.insert("Volume", Value::F64(current.volume));
        }
        if previous.title != current.title {
            changed.insert(
                "Metadata",
                Value::new(build_metadata(current.title.as_deref())),
            );
        }
        changed
    }

    async fn run(
        shared: Arc<Mutex<Shared>>,
        sender: Sender<Command>,
        egui_context: egui::Context,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let connection = zbus::ConnectionBuilder::session()?
            .name(SERVICE_NAME)?
            .serve_at(
                OBJECT_PATH,
                Player {
                    shared: shared.clone(),
                    sender,
                    egui_context: egui_context.clone(),
                },
            )?
            .serve_at(
                OBJECT_PATH,
                Root {
                    egui_context: egui_context.clone(),
                },
            )?
            .build()
            .await?;
        let mut previous = snapshot_of(&shared.lock().unwrap().clone());
        loop {
            async_io::Timer::after(POLL_INTERVAL).await;
            let current = snapshot_of(&shared.lock().unwrap().clone());
            let changed = changed_properties(&previous, &current);
            if !changed.is_empty() {
                let message = zbus::Message::signal(
                    OBJECT_PATH,
                    "org.freedesktop.DBus.Properties",
                    "PropertiesChanged",
                )?
                .build(&(
                    PLAYER_INTERFACE,
                    changed,
                    HashSet::<&'static str>::new(),
                ))?;
                connection.send(&message).await?;
            }
            previous = current;
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::Command;
    use eframe::egui;

    pub struct Mpris;

    impl Mpris {
        pub fn spawn(_egui_context: egui::Context) -> Self {
            Self
        }
        pub fn sync(&self, _playing: bool, _want_play: bool, _volume: f64, _title: Option<String>) {
        }
        pub fn drain(&self) -> Vec<Command> {
            Vec::new()
        }
    }
}

pub use imp::Mpris;

#[cfg(test)]
mod tests {
    use super::imp::{build_metadata, playback_status, split_artist};

    #[test]
    fn status_maps_session_and_intent() {
        assert_eq!(playback_status(true, true), "Playing");
        assert_eq!(playback_status(false, true), "Paused");
        assert_eq!(playback_status(false, false), "Stopped");
    }

    #[test]
    fn artist_split_only_for_artist_dash_song() {
        assert_eq!(
            split_artist("Kraftwerk - Radioactivity").1.as_deref(),
            Some("Kraftwerk")
        );
        assert_eq!(split_artist("Only Title").1, None);
        assert_eq!(split_artist(" - broken").1, None);
        let (title, _) = split_artist("Kraftwerk - Radioactivity");
        assert_eq!(title, "Kraftwerk - Radioactivity");
    }

    #[test]
    fn metadata_carries_stream_url_and_optional_title() {
        let empty = build_metadata(None);
        assert!(empty.contains_key("xesam:url"));
        assert!(!empty.contains_key("xesam:title"));
        let filled = build_metadata(Some("Kunst - Lied"));
        assert_eq!(
            filled["xesam:title"]
                .downcast_ref::<String>()
                .unwrap()
                .as_str(),
            "Kunst - Lied"
        );
        assert_eq!(
            filled["xesam:artist"]
                .downcast_ref::<String>()
                .unwrap()
                .as_str(),
            "Kunst"
        );
    }
}
