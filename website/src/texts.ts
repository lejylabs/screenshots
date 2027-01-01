const repo = "https://github.com/lejylabs/shotlet";
export const store = "https://apps.microsoft.com/detail/9nb2tr1grh5s";

export const texts = {
  title: "Shotlet: fast, open-source screenshots for Windows",
  description: "Capture, annotate, copy and share screenshots on Windows. Free, open source, without an account or telemetry.",
  skip: "Skip to content",
  menu: "Main",
  guide: "Guide",
  download: "Download",
  hero: "Screenshots, ready to paste.",
  lead: "Freeze the screen, choose an area, mark it up, paste it. Shotlet is a small, fast and open-source screenshot tool for Windows.",
  get: "Download for Windows",
  source: "View the source",
  version: "Version",
  since: "for Windows 11 and 10, free",

  demo: {
    picture: "A desktop with a group chat asking where to meet, and a trail map around a lake.",
    canvas: "Frozen screen. Drag with the pointer to choose an area or to draw.",
    tools: "Tools",
    rect: "Rectangle",
    arrow: "Arrow",
    pen: "Pen",
    step: "Numbered step",
    pixelate: "Pixelate",
    redact: "Redact",
    red: "Red",
    yellow: "Yellow",
    green: "Green",
    blue: "Blue",
    new: "New capture",
    undo: "Undo",
    copy: "Copy",
    save: "Save",
    hint: "Drag an area, or click a window",
    caption: "Try it: draw on the selection, or drag outside it for a new one. Copy puts a real picture on your clipboard.",
    copied: "Copied. Paste it into a chat, a mail or a document.",
    refused: "This browser did not allow copying. Save the picture instead.",
    saved: "Sent to your downloads.",
  },

  library: {
    title: "Find it again",
    text: "What you save lands in a library. Search by name, date or tag, or by the window and program a screenshot came from. Editing makes a copy, so the original stays as it was.",
    alt: "The library of Shotlet with buttons for each kind of capture, sample pictures, a search field and a preview of the chosen one.",
  },
  style: {
    title: "Make it presentable",
    text: "Put a picture on a background, with space, shadow and round corners. Your choices are remembered for the next one.",
    alt: "The dialog Background and effects with a chart on a blue background.",
  },
  trim: {
    title: "Record instead",
    text: "An area as MP4 or GIF, with sound, microphone and camera if you want them. Trim it afterwards, or turn one format into the other.",
    alt: "The dialog Trim or convert with a recording and a slider for start and end.",
  },
  upload: {
    title: "Upload to your own place",
    text: "Dropbox, S3-compatible storage, SFTP, FTPS, FTP or your own HTTP server. If you come from ShareX, import your uploaders.",
    more: `<a href="/guide/uploads">Set up a destination</a>`,
    soon: `<b>Coming soon: Shotlet Cloud.</b> Optional online storage for your uploads. You will connect the app once in your browser and get a link for each upload. Sign-up is not open to everyone yet; <a href="https://shotlet.me">see what is planned</a>.`,
    alt: "The choice of destinations and the form for an S3 storage with address, region, bucket and folder.",
  },

  toolbox: "The rest of the toolbox",
  features: [
    ["focus", "Capture exactly what you mean", "A region, a window, a single control, one display or all of them. Take the last region again, or start after a countdown."],
    ["pencil", "Mark it up on the spot", "Shapes, arrows, pen, text, numbered steps, highlight and spotlight, right on the frozen screen."],
    ["shield", "Hide what others should not see", "Solid redaction covers secrets completely. Blurred or pixelated text can sometimes be reconstructed, so keep those for the rest."],
    ["fold-vertical", "Longer than the screen", "Scrolling capture puts long pages and chats together into one picture."],
    ["scan-text", "Take the text, not the picture", "Copy text from anything on screen, read QR codes, pick a color or measure in pixels."],
    ["keyboard", "Let scripts do it", `The same functions work from the <a href="/guide/command-line">command line</a>.`],
  ],

  keysTitle: "Three shortcuts, from anywhere",
  keys: [
    ["E", "Choose an area or window", "Hold Ctrl while releasing to annotate it"],
    ["R", "Quick region", "The same, with its own setting for what happens next"],
    ["S", "Primary display", "The whole screen at once"],
  ],
  keysNote: `Change them, or add up to 16 more. <a href="/guide/shortcuts">All keyboard shortcuts</a>`,

  quiet: "Quiet until you need it",
  figures: [
    ["5.8 MiB", "memory in the tray"],
    ["0 %", "processor in the tray, over 2 minutes"],
    ["89 ms", "to copy a 2560×1440 capture"],
  ],
  figuresNote: `Measured in December 2026 on one Windows 11 PC with an AMD Ryzen; tray values before the window was first opened. <a href="/guide/performance">All measurements, and what was not measured</a>`,

  looks: "Looks the way you like it",
  looksText: "21 looks are built in, and you can make your own. Try a few of them on this page.",
  looksLabel: "Color theme of this page",

  privacy: "Your screen is your business",
  privacyText: [
    "No account, no telemetry. Screenshots stay on your computer: an upload happens only when you start one, or after you switch on automatic uploads.",
    `The app asks GitHub for a new version when its window first opens after a start or after a capture, then at most once a day. You can switch that off, and the copy from the Microsoft Store never asks. <a href="/guide/privacy">More about privacy</a>`,
  ],

  faqTitle: "Questions",
  faq: [
    ["What does it cost?", `Nothing. Shotlet is free, also at work, and its source code is open under the <a href="${repo}/blob/main/LICENSE">GPL</a>. If you like it, you can <a href="https://ko-fi.com/lejy">support it on Ko-fi</a>.`],
    ["Why does Windows warn about the download?", `SmartScreen warns about programs that few people have downloaded and that carry no code-signing certificate. Shotlet does not have one yet; the <a href="/code-signing-policy">code signing policy</a> says what is planned. If the file comes from this page or from <a href="${repo}/releases">GitHub</a>, choose <b>More info</b> and then <b>Run anyway</b>. The copy from the <a href="${store}">Microsoft Store</a> is signed by Microsoft and opens without this warning.`],
    ["Where do my pictures go?", `Into the folder <b>Pictures\\Screenshots</b> on your computer, or another one that you choose in the settings. Nothing is uploaded until you set up a destination yourself.`],
    ["Will I need an account for Shotlet Cloud?", `Only for the cloud itself, which is <a href="https://shotlet.me">coming soon</a>. It is optional: the app stays free and keeps working without an account, and your other upload destinations stay too.`],
    ["Which languages does the app speak?", "English, German, Spanish, French, Portuguese, Simplified Chinese, Hindi, Russian, Indonesian, Bengali, Japanese and Korean. The guide is in English."],
    ["Can I use it on Linux or a Mac?", "You can try it. Packages for Linux are part of every version, and there is a preview for Macs with Apple Silicon. Both are tested automatically but have hardly been tried on real computers. Scrolling capture and recording work on Windows only."],
    ["How do I get rid of it?", `Uninstall it like any other app in Windows, or delete the standalone file. Your screenshots and settings stay, but Windows deletes the settings and library of the copy from the Microsoft Store; the guide says <a href="/guide/settings">where they are</a>.`],
  ],

  news: "New in",
  newsAll: `<a href="/guide/changelog">All versions</a>`,

  getTitle: "Get Shotlet",
  getText: "Free, for Windows 11 and Windows 10 from version 2004, 64-bit.",
  installer: "Download installer",
  standalone: "Standalone program",
  store: "Download from the Microsoft Store",
  getNote: "The installer needs no administrator rights. The questions above explain why SmartScreen may warn about the first download. The copy from the Microsoft Store does not cause this warning.",
  signing: `<a href="/code-signing-policy">Code signing policy</a>: the Windows files offered here are not signed yet, Microsoft signs the copy in its Store. We are applying to the SignPath Foundation for free code signing.`,
  systems: [
    ["Linux", `<a href="${repo}/releases/latest">Packages for x64</a>: deb, rpm, Arch and tar.gz. New and little tested on real desktops.`],
    ["macOS", `<a href="${repo}/releases">Preview for Apple Silicon</a>, not signed by Apple and not part of every version.`],
    ["Good to know", "Shotlet is young: usable every day on Windows, with rough edges."],
  ],

};
