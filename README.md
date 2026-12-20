# Doomsday Radio

## Die Doomsday-Welt

**Doomsday Radio ist unserer Zeit 195 Jahre voraus** — Radio, Geschichten
und Signale aus einer Zukunft, die noch verhindert werden kann. Ein unabhängiges
Online-Radio als zusammenhängende Welt: automatisierte Sendungen, Musik,
Hörspiele, Spiele und Werkzeuge. Jede Komponente ist ein eigener Sender im
Netzwerk — dieser Service ist einer davon.

```text
SOURCE MATERIAL  --->  PRODUCTION  --->  TRANSMISSION  --->  YOU
      lore            services          radio/CDN         [::]
```

`NO SIGNAL IS EVER TRULY LOST // EST. 2222`

Ein kleiner Player für [Doomsday Radio](https://doomsday.radio).

![Oberfläche des Doomsday-Radio-Players](https://github.com/doomsdayradio/player/releases/latest/download/screenshot.png)

## Herunterladen

[Neueste Version für Windows, Linux und macOS](https://github.com/doomsdayradio/player/releases/latest).

- **Windows:** Die `.exe` herunterladen und öffnen.
- **macOS:** Das Archiv entpacken und `Doomsday Radio.app` öffnen (Intel und Apple Silicon).
- **Linux:** Das Archiv entpacken und `doomsday-radio-linux-x64` starten.

Unter Windows und Linux lassen sich Updates über **UPDATES** im Player installieren.
Auf macOS die neue Version herunterladen und die bisherige App ersetzen.

## Bedienung und Portabilität

- **Leertaste:** Wiedergabe starten oder stoppen. **M:** stummschalten.
  Bei Lautstärke 0 stellt **M** oder das Lautsprechersymbol den letzten
  hörbaren Pegel wieder her. Mit Tab lassen sich die Bedienelemente per
  Tastatur erreichen.
- Der Player liest den Titel beim Start und danach etwa alle 15 Sekunden aus
  dem [öffentlichen Icecast-Status](https://stream.doomsday.radio/status-json.xsl).
  Dafür brauchst du keine Zugangsdaten. Fehlt der Titel oder ist der Status
  nicht erreichbar, steht dort „Doomsday Radio“. Die Wiedergabe läuft unabhängig davon.
  Lange Titel werden gekürzt; der vollständige Text erscheint beim Darüberfahren.
- **UPDATES** zeigt verfügbare Versionen, Downloadfortschritt und Fehler an.
  Nach einem Fehler lässt sich die Prüfung dort erneut starten.
- Die Windows-EXE und das Linux-Programm bleiben einzelne portable Dateien:
  Logo, Schrift und Symbole sind eingebettet. Es gibt keine zusätzlichen
  UI-Dateien, keinen Browser und keine Asset-Downloads beim Start.
  Die Linux-Desktopintegration und das macOS-App-Bundle bleiben optional bzw.
  plattformspezifisch wie bisher.
- Die Spektrumanalyse verarbeitet nur neue Audioblöcke; zwischen ihnen laufen
  die Pegel weich weiter. Ohne Wiedergabe gibt es keine dauerhafte Animation.
  Bei stummem Ton oder Verbindungsversuchen wird seltener neu gezeichnet.

Updates werden vor dem Ersetzen der Programmdatei auf Größe und SHA-256-Prüfsumme
geprüft; anschließend startet der Player neu. Die Installation muss wie bisher
im Player ausgelöst werden.

## Selbst kompilieren

Benötigt werden [Rust](https://rustup.rs/) ab Version 1.88 und Git sowie
MSVC Build Tools (Windows), Xcode Command Line Tools (macOS) oder
Desktop- und Audio-Entwicklungspakete (Linux).

```sh
git clone https://github.com/doomsdayradio/player.git
cd player
cargo build --locked --release
```

Die fertige Programmdatei liegt unter `target/release`.
Release-Builds priorisieren eine kleine Datei (`opt-level = "z"`, Fat LTO),
ohne die Schrift-Fallbacks für internationale Titel zu entfernen.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

Den Titelabruf bei bestehender Internetverbindung separat prüfen:

```sh
cargo test --locked now_playing::tests::live_icecast_status_is_readable -- --ignored --exact --nocapture
```
