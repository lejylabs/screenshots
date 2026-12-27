# Performance- und Sicherheits-Audit

Stand: 2026-12-26, Ausgangspunkt Commit `a5ac67f`. Rechner: Ryzen-Entwicklungs-PC, Radeon RX 9070 XT, ein Bildschirm mit 2560×1440 bei 360 Hz, Windows 11 Build 26300. Das sind Werte dieses einen PCs, keine Zusage für andere Hardware.

**Wie gemessen wurde:** Leerlauf mit der ausgelieferten Release-EXE. Alle anderen Werte stammen aus dem optimierten Profil `release-fast` (ohne LTO) mit künstlichen Bildern. Die Zwischenablage lag in einer privaten Windows-Station; der echte Bildschirm und die echte Zwischenablage wurden nicht benutzt.

## Messwerte gegen die Budgets

| Bereich | Budget | Vorher | Nachher | Ergebnis |
| --- | --- | --- | --- | --- |
| Tray-CPU, Fenster nie offen, 120 s | ≤ 0,1 % eines Kerns | 0 % | unverändert | gut, Budget verlangt aber 5 min |
| Tray-RAM, Fenster nie offen | ≤ 50 MiB | 5,8 MiB | unverändert | gut |
| Tray-RAM nach Schließen des Fensters | Leerlauf + 16 MiB nach 30 s | 37,3 MiB, nach 7 s 7,9 MiB | unverändert | gut |
| Kopieren 1440p, p95 (12 Läufe) | ≤ 300 ms | 357 ms | 89 ms | vorher verfehlt |
| Kopieren 4K, p95 (12 Läufe) | ≤ 500 ms | 721 ms | 142 ms | vorher verfehlt |
| Bild vom Aufnahmeprozess holen 1440p, p95 (100 Läufe) | Teil der 150 ms | 47,7 ms | 27,3 ms | Teilstrecke |
| Bild vom Aufnahmeprozess holen 4K, p95 (100 Läufe) | Teil der 250 ms | 79,0 ms | 39,8 ms | Teilstrecke |
| RAM während Video 1440p | kein eigenes Budget | +1.071 MiB | +253 MiB | deutlich besser |
| RAM während Video 4K | kein eigenes Budget | +2.129 MiB | +503 MiB | deutlich besser |
| CPU während Video 1440p | kein eigenes Budget | 52 % eines Kerns | 70 % eines Kerns | Preis für weniger RAM |

Beim Kopieren ist nur die Ausgabe in die Zwischenablage gemessen, nicht das Zuschneiden davor.

Weitere Messungen ohne Änderung:

- **Scroll-Vergleich:** 2,7 ms im Median bei 1440p und 6,0 ms bei 4K. Der quadratische Vergleich ist kein Problem.
- **GIF:** Ändert sich das ganze Bild, dauert ein Bild bei 1440p 345 ms. Statt 12 sind dann etwa 3 Bilder pro Sekunde möglich. Kleine Änderungen brauchen etwa 1 ms.

## Behoben

1. **Kopieren zu langsam.** `apps/desktop/src/file_clipboard_output.rs` nutzte die Stufe `Balanced`. Jetzt nutzt derselbe Encoder Stufe 1. Das PNG in der Zwischenablage wird größer (Testbild: 3,3 statt 2,0 MiB), das Bild bleibt verlustfrei.
2. **5-ms-Pausen beim Bildtransport.** `apps/desktop/src/capture_worker_transport.rs` wartet die ersten 200 Male nur 0,5 ms und danach wieder 5 ms. Betrifft Aufnahme und Kopieren.
3. **Hoher RAM-Verbrauch bei Video.** Der Windows-Encoder hielt etwa 70 volle Bilder vor. `crates/app-core/src/screen_recording.rs` schaltet das mit `MF_LOW_LATENCY` ab. Die Testdatei wurde dabei etwa halb so groß (14,5 statt 29,7 MB). Die Bildqualität wurde nicht verglichen.
4. **Aufnahme ging bei einem Lesefehler verloren.** Konnte der Bildschirm kurz nicht gelesen werden, wurde die ganze Datei gelöscht. Jetzt bleibt das letzte Bild stehen und die Aufnahme läuft weiter. Mit echtem Sperrbildschirm oder UAC nicht geprüft.
5. **Meldung im Tray ohne Vorschau.** Das Vorschaubild wurde im Tray-Betrieb verworfen. Außerdem ging die Meldung verloren, wenn das Overlay gerade noch abgebaut wurde. Beides ist behoben, mit Test in `crates/app-ui/src/desktop_message.rs`.
6. **Scroll-Aufnahme hielt das ganze Standbild fest.** `crates/app-ui/src/screen_jobs.rs` gibt es vor dem Scrollen frei (14 MiB bei 1440p, 32 MiB bei 4K; berechnet).

Nachtrag vom 2026-12-27:

7. **Aufnahmeprozess startet mit dem Hotkey.** Bisher startete er erst nach den Grafikfunktionen, jetzt gleichzeitig (`prepare` in `apps/desktop/src/capture_worker.rs`). Hotkey-Aufnahme bei 1440p ab fertiger Grafik, je 100 Läufe: 47,7 ms vorher, 32 ms nachher im Median. Angenommen sind 25 ms Grafikstart. Ein ungenutzter Prozess beendet sich nach etwa 5 s selbst.
8. **„Nur kopieren“ gibt das Bild nach 10 Minuten frei**, solange kein Fenster offen ist und kein Speichern fehlschlug.
9. **Angepinnte Bilder sind zusammen auf 256 MiB begrenzt**, zusätzlich zu den 12 Stück.
10. **`cargo xtask bench`** vergleicht die Aufnahmezeiten mit `config/performance-baseline.json`, ohne Fenster und ohne Eingaben.

Geprüft und verworfen: Pixel direkt aus dem Speicher des Aufnahmeprozesses lesen. Der Transport dauert bei 1440p noch 4,9 ms, das hätte gut 1 ms gespart.

Die Werte in `region-latency.md` enthalten den eigenen Aufnahmeprozess nicht. Die Zeit vom Hotkey bis zum sichtbaren Overlay ist für die ausgelieferte App weiter nicht gemessen.

## Offen, nach Wirkung sortiert

| Fund | Stelle | Beleg | Vorschlag | Risiko |
| --- | --- | --- | --- | --- |
| Scroll-Aufnahme braucht kurz das Doppelte ihres Ergebnisses | `crates/app-core/src/scroll_join.rs`, `push` | gemessen: Spitze 750 MiB bei 253 MiB Ergebnis, Testbild eingeschlossen | in Blöcken speichern | mittlerer Umbau |
| Video mit Hardware-Encoder | `crates/app-core/src/screen_recording.rs`, `VideoFile::new` | gemessen: 125 MiB und 50 % CPU, danach bleiben aber 67 MiB belegt | nur in einem eigenen Prozess | Treiberunterschiede |
| Volle GIF-Bilder werden auch bei voller Warteschlange kopiert | `crates/app-core/src/screen_recording.rs`, `try_send` | gemessen: 1,3 ms je Bild bei 1440p | vorher prüfen | gering, wenig Nutzen |
| Zugangsdaten werden nach dem Speichern nicht überall im RAM überschrieben | `crates/app-ui/src/workspace/storage_form.rs`, `save_storage_form` | gelesen | `Zeroizing` verwenden | gering |
| Wenig begründetes `unsafe` in neuen Dateien | `screen_recording.rs`, `screen_area.rs` | gelesen | `SAFETY`-Kommentare ergänzen | keins |

## Sicherheit

Gelesen und in Ordnung:

- Updates sind signiert (Ed25519) und werden nach Größe und SHA-256 geprüft.
- HTTP-Uploads folgen keinen Weiterleitungen und haben Zeitlimits. FTPS verlangt TLS 1.2, SFTP einen festen Host-Schlüssel.
- Zugangsdaten liegen in der Windows-Anmeldeinformationsverwaltung. Die vorhandene Einstellungsdatei enthält kein Feld für Geheimnisse, die Datei-Logs enthalten keine Feldwerte.
- Die Pipe für Upload-Zugangsdaten hat eigene Zugriffsrechte und lehnt entfernte Clients ab.
- Größenlimits greifen vor dem Dekodieren.
- Die geprüften `unwrap`-Stellen außerhalb der Tests sind durch vorherige Prüfungen abgesichert; das war eine Durchsicht der wichtigsten Dateien, kein Beweis.

Ausgeführt: `cargo deny check` ohne Befund.

## Nicht geprüft

- Hotkey bis sichtbares Overlay in der ausgelieferten App. Der ältere Wert von 73 ms enthält den Aufnahmeprozess nicht.
- Speicher nach 50 Wiederholungen von Overlay, Meldung, Pins und Stopp-Leiste. Auf Wunsch abgebrochen.
- GPU-Speicher und Wakeups, CPU bei offenen Pins, mehrere Monitore, andere Skalierungen, echte Uploads.

## Einordnung des Guides

| Punkt | Einordnung | Grund |
| --- | --- | --- |
| Feste Toolchain, `--locked`, `cargo deny` | gilt | bereits vorhanden |
| Fat LTO, eine Codegen-Unit | gilt | bereits vorhanden |
| Begrenzte Queues, Limits vor dem Dekodieren, Zeitlimits | gilt | entspricht `AGENTS.md` |
| Geheimnisse und Logs schützen | gilt | Desktop-App mit Upload-Zugängen |
| `unsafe` verbieten | gilt angepasst | Win32 braucht es; klein halten und begründen |
| Strenge Clippy-Regeln | gilt angepasst | gezielt statt für das ganze Projekt |
| Ohne C-Toolchain bauen | gilt angepasst | SQLite, WebP, TLS und curl enthalten C-Code |
| Isolation | gilt angepasst | Kindprozesse und Windows-Jobs statt systemd |
| SSRF-Schutz und Weiterleitungen | gilt angepasst | Nutzer wählen ihr Ziel selbst |
| mimalloc, PGO | gilt nicht derzeit | kein gemessener Nutzen, Leerlauf ist schon klein |
| `target-cpu=native` | gilt nicht | die EXE muss auf anderen PCs laufen |
| HTTP-Server, Postgres, Redis, Nginx, systemd, Cookies/CSRF, IDOR | gilt nicht | die App ist kein Server |

Für `screenshot-cloud` lohnt sich ein eigenes Audit: Ein Server mit fremden Uploads ist genau der Fall, für den der Guide geschrieben ist. Das Projekt wurde hier nicht untersucht.
