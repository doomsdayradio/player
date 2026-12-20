# Betriebsentscheidungen für den Desktop-Player

## Öffentliche Titelinformationen statt eingebetteter Zugangsdaten

Der Player liest den [Icecast-Status](https://stream.doomsday.radio/status-json.xsl)
über HTTPS. Er verwendet aus `listenurl` nur den Pfad zur Auswahl von `/live`.
Die Wiedergabe nutzt weiterhin die feste HTTPS-Adresse. Die Abfrage läuft
im Hintergrund mit acht Sekunden Zeitlimit und 15 Sekunden Pause zwischen
den Abrufen. Der Live-Test ist optional, damit ein Ausfall des Senders
keine Veröffentlichung blockiert.

Ein in Downloads eingebetteter Lesetoken ist nicht geheim. Seit Commit
`cbd735a` konnten ältere Workflows ihn in Windows-, Linux- und macOS-Builds
übernehmen. Bei `build-17-1` lief die nur mit gesetztem Token ausgeführte
Zugriffsprüfung erfolgreich. Den damaligen Token daher als offengelegt behandeln.

1. Falls andere Dienste denselben Token verwenden, deren Zugänge trennen.
   Den alten Token bei ntfy widerrufen. Das Entfernen des GitHub-Secrets
   allein macht bereits verteilte Kopien nicht ungültig.
2. Im Player-Repository das überflüssige Secret `NTFY_TOKEN` und die
   Variablen `NTFY_URL` und `NTFY_TOPIC` entfernen. `NTFY_DOOMSDAY_BUILDS`
   bleibt ausschließlich für die separaten Workflow-Benachrichtigungen.
3. Die bereinigte Version veröffentlichen. Ältere Player können nach dem
   Widerruf den Titelzugriff verlieren, aber weiterhin den Stream abspielen.
   Auch bei einer Rücknahme keine Zugangsdaten erneut einbetten.
