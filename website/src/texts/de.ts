import type { Texts } from "./index";

const repo = "https://github.com/lejylabs/shotlet";

export const de: Texts = {
  title: "Shotlet: schnelle, quelloffene Screenshots für Windows",
  description: "Screenshots aufnehmen, beschriften, kopieren und teilen. Kostenlos und quelloffen für Windows, ohne Konto und ohne Telemetrie.",
  skip: "Zum Inhalt",
  menu: "Hauptmenü",
  guide: "Anleitung",
  download: "Download",
  other: "English",
  hero: "Screenshots, fertig zum Einfügen.",
  lead: "Bildschirm einfrieren, Bereich wählen, beschriften, einfügen. Shotlet ist ein kleines, schnelles und quelloffenes Screenshot-Programm für Windows.",
  get: "Für Windows herunterladen",
  source: "Quellcode ansehen",
  version: "Version",
  since: "für Windows 11 und 10, kostenlos",

  demo: {
    picture: "Ein Desktop mit einem Gruppenchat, in dem jemand nach dem Treffpunkt fragt, und einer Wanderkarte um einen See.",
    canvas: "Eingefrorener Bildschirm. Ziehe mit dem Zeiger, um einen Bereich zu wählen oder zu zeichnen.",
    tools: "Werkzeuge",
    rect: "Rechteck",
    arrow: "Pfeil",
    pen: "Stift",
    step: "Nummer",
    pixelate: "Verpixeln",
    redact: "Schwärzen",
    red: "Rot",
    yellow: "Gelb",
    green: "Grün",
    blue: "Blau",
    new: "Neue Aufnahme",
    undo: "Rückgängig",
    copy: "Kopieren",
    save: "Speichern",
    hint: "Bereich ziehen oder Fenster anklicken",
    caption: "Probier es aus: Zeichne in die Auswahl oder zieh außerhalb eine neue auf. Kopieren legt ein echtes Bild in deine Zwischenablage.",
    copied: "Kopiert. Füge es in einen Chat, eine Mail oder ein Dokument ein.",
    refused: "Dieser Browser hat das Kopieren nicht erlaubt. Speichere das Bild stattdessen.",
    saved: "Liegt bei deinen Downloads.",
  },

  library: {
    title: "Alles wiederfinden",
    text: "Was du speicherst, landet in einer Bibliothek. Such nach Name, Datum oder Tag oder nach dem Fenster und Programm, aus dem ein Screenshot stammt. Beim Bearbeiten entsteht eine Kopie, das Original bleibt, wie es war.",
    alt: "Die Bibliothek von Shotlet mit elf Beispielbildern, einem Suchfeld und einer Vorschau des gewählten Bildes.",
  },
  style: {
    title: "Vorzeigbar machen",
    text: "Leg ein Bild auf einen Hintergrund, mit Abstand, Schatten und runden Ecken. Deine Auswahl wird für das nächste Bild gemerkt.",
    alt: "Der Dialog Hintergrund und Effekte mit einem Diagramm auf blauem Hintergrund.",
  },
  trim: {
    title: "Oder gleich aufnehmen",
    text: "Einen Bereich als MP4 oder GIF, auf Wunsch mit Ton, Mikrofon und Kamera. Danach kürzen oder das eine Format in das andere umwandeln.",
    alt: "Der Dialog zum Kürzen und Umwandeln mit einer Aufnahme und einem Regler für Anfang und Ende.",
  },
  upload: {
    title: "Hochladen, wohin du willst",
    text: "S3-kompatibler Speicher, SFTP, FTPS, FTP oder dein eigener HTTP-Server. Wenn du von ShareX kommst, importierst du deine Uploader.",
    more: `<a href="/guide/uploads" hreflang="en">Ein Ziel einrichten</a> (Englisch)`,
    alt: "Das Formular für einen S3-Speicher mit Adresse, Region, Bucket und Ordner.",
  },

  toolbox: "Was noch dabei ist",
  features: [
    ["focus", "Genau das aufnehmen, was du meinst", "Einen Bereich, ein Fenster, ein einzelnes Bedienelement, einen Bildschirm oder alle. Den letzten Bereich noch einmal, oder erst nach einem Countdown."],
    ["pencil", "Sofort beschriften", "Formen, Pfeile, Stift, Text, Nummern, Textmarker und Spotlight, direkt auf dem eingefrorenen Bildschirm."],
    ["shield", "Verbergen, was andere nichts angeht", "Schwärzen verdeckt Geheimnisse vollständig. Verwischter oder verpixelter Text lässt sich manchmal rekonstruieren, nimm das nur für den Rest."],
    ["fold-vertical", "Länger als der Bildschirm", "Die Scroll-Aufnahme setzt lange Seiten und Chats zu einem Bild zusammen."],
    ["scan-text", "Den Text statt des Bildes", "Kopiere Text von überall auf dem Bildschirm, lies QR-Codes, nimm eine Farbe auf oder miss in Pixeln."],
    ["keyboard", "Skripte machen lassen", `Dieselben Funktionen gibt es über die <a href="/guide/command-line" hreflang="en">Kommandozeile</a>.`],
  ],

  keysTitle: "Drei Tastenkürzel, von überall",
  ctrl: "Strg",
  shift: "Umschalt",
  keys: [
    ["E", "Bereich oder Fenster wählen", "Beim Loslassen Strg halten, um es zu beschriften"],
    ["R", "Schneller Bereich", "Dasselbe, mit eigener Einstellung für das Danach"],
    ["S", "Hauptbildschirm", "Der ganze Bildschirm auf einmal"],
  ],
  keysNote: `Du kannst sie ändern und bis zu 16 weitere anlegen. <a href="/guide/shortcuts" hreflang="en">Alle Tastenkürzel</a> (Englisch)`,

  quiet: "Still, bis du es brauchst",
  figures: [
    ["5,8 MiB", "Arbeitsspeicher im Infobereich"],
    ["0 %", "Prozessor im Infobereich, über 2 Minuten"],
    ["89 ms", "zum Kopieren einer Aufnahme mit 2560×1440"],
  ],
  figuresNote: `Gemessen im Dezember 2026 auf einem Windows-11-PC mit AMD Ryzen; die Werte im Infobereich, bevor das Fenster zum ersten Mal offen war. <a href="/guide/performance" hreflang="en">Alle Messungen, und was nicht gemessen wurde</a> (Englisch)`,

  looks: "So, wie es dir gefällt",
  looksText: "21 Designs sind eingebaut, und du kannst eigene anlegen. Probier ein paar davon auf dieser Seite aus.",
  looksLabel: "Farben dieser Seite",

  privacy: "Dein Bildschirm geht nur dich etwas an",
  privacyText: [
    "Kein Konto, keine Telemetrie. Screenshots bleiben auf deinem Computer: Hochgeladen wird nur, wenn du es startest oder das automatische Hochladen einschaltest.",
    `Die App fragt bei GitHub nach einer neuen Version, wenn ihr Fenster nach dem Start zum ersten Mal aufgeht, danach höchstens einmal am Tag. Das lässt sich abschalten. <a href="/guide/privacy" hreflang="en">Mehr zum Datenschutz der App</a> (Englisch)`,
  ],

  faqTitle: "Fragen",
  faq: [
    ["Was kostet es?", `Nichts. Shotlet ist kostenlos, auch bei der Arbeit, und der Quellcode steht offen unter der <a href="${repo}/blob/main/LICENSE" hreflang="en">GPL</a>. Wenn es dir gefällt, kannst du es <a href="https://ko-fi.com/lejy">auf Ko-fi unterstützen</a>.`],
    ["Warum warnt Windows vor dem Download?", `SmartScreen warnt vor Programmen, die erst wenige heruntergeladen haben und die kein Zertifikat zur Codesignatur tragen. So ein Zertifikat kostet jedes Jahr Geld, und Shotlet hat noch keins. Wenn die Datei von dieser Seite oder von <a href="${repo}/releases">GitHub</a> stammt, wähle <b>Weitere Informationen</b> und dann <b>Trotzdem ausführen</b>.`],
    ["Wo landen meine Bilder?", `Im Ordner <b>Bilder\\Screenshots</b> auf deinem Computer oder in einem anderen, den du in den Einstellungen wählst. Hochgeladen wird nichts, solange du nicht selbst ein Ziel einrichtest.`],
    ["Welche Sprachen kann die App?", "Deutsch und Englisch. Die Anleitung gibt es auf Englisch."],
    ["Läuft es auch auf Linux oder dem Mac?", "Du kannst es ausprobieren. Pakete für Linux gehören zu jeder Version, und für Macs mit Apple Silicon gibt es eine Vorschau. Beides wird automatisch getestet, wurde aber kaum auf echten Computern benutzt. Scroll-Aufnahme und Videos gibt es nur unter Windows."],
    ["Wie werde ich es wieder los?", `Deinstalliere es wie jede andere App in Windows oder lösche die einzelne Datei. Deine Screenshots und Einstellungen bleiben; <a href="/guide/settings" hreflang="en">wo sie liegen</a>, steht in der Anleitung.`],
  ],

  news: "Neu in",
  newsAll: `<a href="/guide/changelog" hreflang="en">Alle Versionen</a> (Englisch)`,

  getTitle: "Shotlet holen",
  getText: "Kostenlos, für Windows 11 und Windows 10 ab Version 2004, 64&nbsp;Bit.",
  installer: "Installer herunterladen",
  standalone: "Einzelnes Programm",
  getNote: "Der Installer braucht keine Administratorrechte. Warum SmartScreen beim ersten Download warnen kann, steht oben bei den Fragen.",
  systems: [
    ["Linux", `<a href="${repo}/releases/latest">Pakete für x64</a>: deb, rpm, Arch und tar.gz. Neu und auf echten Desktops wenig getestet.`],
    ["macOS", `<a href="${repo}/releases">Vorschau für Apple Silicon</a>, nicht von Apple signiert und nicht in jeder Version dabei.`],
    ["Gut zu wissen", "Shotlet ist jung: unter Windows jeden Tag benutzbar, aber mit Ecken und Kanten."],
  ],

  footer: {
    legal: "Rechtliches",
    imprint: ["/de/impressum", "Impressum"],
    privacy: ["/de/datenschutz", "Datenschutz"],
    project: "Projekt",
    changelog: "Änderungen",
    problem: "Problem melden",
    support: "Auf Ko-fi unterstützen",
  },
};
