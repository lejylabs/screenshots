// The color themes of the app, read from its source while the page is built.
import tokens from "../../crates/app-ui/src/ui/tokens.rs?raw";

// Themes whose own colors are legible on this page without the adjustments the app makes.
const shown = {
  CatppuccinMocha: "Catppuccin Mocha",
  Dracula: "Dracula",
  TokyoNight: "Tokyo Night",
  Nord: "Nord",
  GruvboxDark: "Gruvbox Dark",
  GitHubLight: "GitHub Light",
};

export const themes = Object.entries(shown).map(([id, name]) => {
  const values = tokens.match(new RegExp(`UiTheme::${id} => colors\\(\\[([^\\]]+)\\]`))?.[1];
  const colors = values?.split(",").map((value) => value.trim().replace("0x", "#"));
  if (colors?.length !== 11) throw new Error(`The colors of ${name} are not in tokens.rs`);
  const [background, surface, bar, border, text, muted, accent] = colors as string[];
  return { name, light: id === "GitHubLight", background, surface, bar, border, text, muted, accent };
});
