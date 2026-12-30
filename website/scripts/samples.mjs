// Draws the sample screenshots that the app shows in the pictures of the guide and the website.
//   bun scripts/samples.mjs <folder>
import { mkdirSync, readFileSync } from "node:fs";
import sharp from "sharp";

const folder = process.argv[2] ?? "../target/ui-samples";
mkdirSync(folder, { recursive: true });
const mono = "font-family=\"Consolas, 'Cascadia Mono', monospace\"";
const text = (x, y, size, fill, content, more = "") => `<text x="${x}" y="${y}" font-size="${size}" fill="${fill}" ${more}>${content}</text>`;
const rect = (x, y, w, h, fill, rx = 0, more = "") => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${rx}" fill="${fill}" ${more}/>`;
const each = (items, draw) => items.map(draw).join("");

const scene = readFileSync(new URL("../src/assets/scene.svg", import.meta.url), "utf8");
const map = scene.match(/<g clip-path="url\(#map\)">([\s\S]*?)\n  <\/g>/)[1];

const landscape = (w, h, sky, far, near, sun) => `
  <defs><linearGradient id="sky" x2="0" y2="1"><stop stop-color="${sky[0]}"/><stop offset="1" stop-color="${sky[1]}"/></linearGradient></defs>
  ${rect(0, 0, w, h, "url(#sky)")}
  <circle cx="${w * 0.7}" cy="${h * 0.36}" r="${h * 0.09}" fill="${sun}"/>
  <path fill="${far}" d="M0 ${h * 0.62}L${w * 0.16} ${h * 0.42} ${w * 0.27} ${h * 0.55} ${w * 0.43} ${h * 0.32} ${w * 0.6} ${h * 0.58} ${w * 0.76} ${h * 0.44} ${w} ${h * 0.64}V${h}H0Z"/>
  <path fill="${near}" d="M0 ${h * 0.8}L${w * 0.2} ${h * 0.64} ${w * 0.4} ${h * 0.78} ${w * 0.58} ${h * 0.66} ${w * 0.82} ${h * 0.82} ${w} ${h * 0.7}V${h}H0Z"/>`;

const code = [
  ["#c792ea", "fn", " nearest", "(point: Point, places: &amp;[Place]) -> Option&lt;&amp;Place&gt; {"],
  ["#d5dae3", "    places", "", ""],
  ["#d5dae3", "        .iter()", "", ""],
  ["#d5dae3", "        .filter(|place| place.open)", "", ""],
  ["#d5dae3", "        .min_by(|a, b| {", "", ""],
  ["#82aaff", "            distance(point, a.at)", "", ""],
  ["#82aaff", "                .total_cmp(&amp;distance(point, b.at))", "", ""],
  ["#d5dae3", "        })", "", ""],
  ["#d5dae3", "}", "", ""],
];
const hours = [22, 18, 16, 15, 19, 34, 52, 61, 48, 40, 37, 44, 58, 49, 42, 46, 63, 88, 97, 84, 66, 51, 38, 27];

const pictures = [
  // Power use of a home
  [1920, 1080, `${rect(0, 0, 1920, 1080, "#f5f6f8")}${rect(0, 0, 1920, 120, "#17324d")}${text(80, 78, 44, "#fff", "Power at home", 'font-weight="600"')}
    ${each([["Today", "8.4 kWh"], ["This week", "51 kWh"], ["Solar", "3.1 kWh"]], ([name, value], i) => `${rect(80 + i * 600, 180, 560, 200, "#fff", 18)}${text(120 + i * 600, 250, 32, "#667085", name)}${text(120 + i * 600, 330, 62, "#17324d", value, 'font-weight="700"')}`)}
    ${rect(80, 430, 1760, 570, "#fff", 18)}${each(hours, (value, i) => rect(130 + i * 70, 940 - value * 4.4, 44, value * 4.4, i === 18 ? "#e4823a" : "#4f8fc0", 6))}`],
  // Recipe
  [900, 1200, `${rect(0, 0, 900, 1200, "#fffaf2")}${rect(0, 0, 900, 470, "#d9683c")}<circle cx="450" cy="250" r="180" fill="#fff"/><circle cx="450" cy="250" r="145" fill="#e9a23b"/>
    ${each([[400, 200], [510, 230], [430, 310], [500, 160], [370, 270]], ([x, y]) => `<circle cx="${x}" cy="${y}" r="22" fill="#b83b2e"/>`)}${each([[460, 240], [350, 220], [530, 300]], ([x, y]) => `<circle cx="${x}" cy="${y}" r="13" fill="#4c7a3f"/>`)}
    ${text(70, 570, 62, "#3a241a", "Tomato tart", 'font-weight="700"')}${text(70, 625, 32, "#8a6a58", "45 minutes, serves four")}
    ${each(["1 roll of puff pastry", "500 g ripe tomatoes", "150 g soft cheese", "2 spoons of mustard", "Fresh basil"], (line, i) => `<circle cx="84" cy="${712 + i * 84}" r="9" fill="#d9683c"/>${text(116, 724 + i * 84, 36, "#3a241a", line)}`)}`],
  // Notes
  [1280, 720, `${rect(0, 0, 1280, 720, "#fff")}${rect(0, 0, 320, 720, "#eef1f0")}${text(40, 70, 30, "#1d4b43", "Notes", 'font-weight="700"')}
    ${each(["Garden", "Bike repair", "Books to read", "Trip in May"], (line, i) => `${i === 0 ? rect(20, 100, 280, 62, "#cfe3dc", 10) : ""}${text(40, 140 + i * 70, 24, "#33413e", line)}`)}
    ${text(380, 100, 46, "#1d4b43", "Garden", 'font-weight="700"')}${each([["Sow lettuce and radishes", 1], ["Repot the lemon tree", 1], ["Fix the drip hose", 0], ["Order tomato plants", 0], ["Build the raised bed", 0]], ([line, done], i) => `${rect(380, 160 + i * 88, 40, 40, done ? "#2f8f7a" : "#fff", 8, 'stroke="#2f8f7a" stroke-width="3"')}${done ? `<path d="M390 ${181 + i * 88}l8 9 14-18" fill="none" stroke="#fff" stroke-width="4"/>` : ""}${text(448, 190 + i * 88, 30, done ? "#8a9a96" : "#22302d", line)}`)}`],
  // Week timeline
  [1600, 500, `${rect(0, 0, 1600, 500, "#fdfdfe")}${each(["Mon", "Tue", "Wed", "Thu", "Fri"], (day, i) => `${rect(i * 320, 0, 2, 500, "#e3e6ec")}${text(28 + i * 320, 54, 30, "#59616e", day)}`)}
    ${each([[20, 90, 560, "#6d5bd0", "Workshop"], [660, 90, 280, "#2f8f7a", "Library"], [1300, 90, 280, "#d9683c", "Dinner"], [340, 190, 280, "#3f7fc1", "Swimming"], [980, 190, 600, "#c2497c", "Visit from Nora"], [20, 290, 280, "#2f8f7a", "Call the bank"], [660, 290, 600, "#6d5bd0", "Paint the kitchen"]], ([x, y, w, fill, name]) => `${rect(x, y, w, 76, fill, 12)}${text(x + 24, y + 48, 28, "#fff", name)}`)}`],
  [1920, 1080, landscape(1920, 1080, ["#2a4a7c", "#f0b48a"], "#6d6a9c", "#33406b", "#ffe2b0")],
  // Train on the phone
  [900, 1200, `${rect(0, 0, 900, 1200, "#0f2a3f")}${text(70, 130, 40, "#9fc3dc", "Next train")}${text(70, 250, 110, "#fff", "14:32", 'font-weight="700"')}${text(70, 320, 38, "#9fc3dc", "Platform 4, on time")}
    ${rect(50, 390, 800, 740, "#fff", 36)}<path d="M130 480V1040" stroke="#e4823a" stroke-width="10"/>${each([["14:32", "Harbour"], ["14:51", "Old Town"], ["15:08", "Riverside"], ["15:24", "Mill Lane"], ["15:40", "Fox Hill"]], ([time, stop], i) => `<circle cx="130" cy="${480 + i * 140}" r="20" fill="#fff" stroke="#e4823a" stroke-width="9"/>${text(190, 494 + i * 140, 38, "#59616e", time)}${text(340, 494 + i * 140, 40, "#14212c", stop, 'font-weight="600"')}`)}`],
  // Code
  [1280, 720, `${rect(0, 0, 1280, 720, "#1d2128")}${rect(0, 0, 1280, 64, "#292e37")}${text(36, 42, 24, "#c9ced8", "places.rs")}<g ${mono} font-size="27" xml:space="preserve">${each(code, ([fill, head, name, rest], i) => `<text x="96" y="${140 + i * 58}" fill="#d5dae3" xml:space="preserve"><tspan fill="${fill}">${head}</tspan><tspan fill="#82aaff">${name}</tspan>${rest}</text>${text(60, 140 + i * 58, 27, "#5d6574", i + 1, 'text-anchor="end"')}`)}</g>`],
  // Colors
  [1600, 500, each(["#16324f", "#2a6f97", "#5fb0b7", "#f2d492", "#f29559", "#c8553d"], (color, i) => `${rect(i * 267, 0, 268, 500, color)}${text(i * 267 + 28, 456, 30, i === 3 || i === 2 ? "#16324f" : "#fff", color)}`)],
  // Reading statistics
  [1920, 1080, `${rect(0, 0, 1920, 1080, "#1c1a2b")}${text(110, 160, 64, "#fff", "A year of reading", 'font-weight="700"')}${text(110, 225, 36, "#a9a3cc", "31 books, 9,412 pages")}
    <path d="M110 860C300 820 380 640 560 690S820 480 980 540 1240 360 1400 420 1640 250 1810 290V960H110Z" fill="#6d5bd0" opacity=".35"/><path d="M110 860C300 820 380 640 560 690S820 480 980 540 1240 360 1400 420 1640 250 1810 290" fill="none" stroke="#b3a6ff" stroke-width="12"/>
    ${each(["Jan", "Mar", "May", "Jul", "Sep", "Nov"], (month, i) => text(110 + i * 320, 1020, 32, "#a9a3cc", month))}`],
  [900, 1200, landscape(900, 1200, ["#1b2c4f", "#c66b7c"], "#5c4f80", "#2a2a50", "#ffd9a8")],
  // The map from the website, as a window on a desktop. The overlay test expects it at 270, 110.
  [1280, 720, `${landscape(1280, 720, ["#33406b", "#e59a7c"], "#5b4f7c", "#3b3a61", "#f3b48f")}
    <defs><clipPath id="window"><path d="M270 154H1200V582a8 8 0 0 1-8 8H278a8 8 0 0 1-8-8Z"/></clipPath></defs>
    ${rect(266, 112, 938, 484, "#000", 10, 'opacity=".22"')}<path fill="#f3f4f1" d="M278 110H1192a8 8 0 0 1 8 8V154H270V118a8 8 0 0 1 8-8Z"/>${text(292, 139, 17, "#262b26", "Trail map", 'font-weight="600"')}
    <path stroke="#59616e" stroke-width="1.6" fill="none" d="M1168 127l10 10M1178 127l-10 10"/>
    <g clip-path="url(#window)"><g transform="translate(270 154) scale(1.3286) translate(-470 -130)" font-size="15">${map}</g></g>
    ${rect(290, 172, 236, 92, "#fff", 8, 'stroke="#cfd4c4"')}${text(310, 206, 19, "#262b26", "Saturday hike", 'font-weight="700"')}${text(310, 238, 16, "#5b6454", "8.4 km, 2 h 40 min")}`],
];

await Promise.all(
  pictures.map(([w, h, body], index) =>
    sharp(Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" font-family="'Segoe UI', sans-serif">${body}</svg>`))
      .png()
      .toFile(`${folder}/${index}.png`),
  ),
);
