# Shotlet design system

A native GPUI workbench with four appearances and color themes. The image is the work; the
interface helps it move from capture to annotation to explicit output.

## Appearances

| Appearance | Character | Geometry | UI fonts |
| --- | --- | --- | --- |
| Dark | Neutral charcoal, grayscale controls, restrained borders | 6px controls / 8px panels | Segoe UI / system / Cantarell |
| Oldschool | Compact task menu, blue selection, colorful function icons | Square controls, small tools | Segoe UI / DejaVu Sans |
| Classic (default) | One Dark workbench: slim title bar, dense controls; editor `#282c33`, panels `#2f343e`, accent `#74ade8` | 6px controls / 8px panels, 36px titlebar, 16px rem / 14px body | Segoe UI / system / Cantarell |
| Shotlet | Dark throughout, in the logo colors: bars `#16191e`, editor `#1b1e24`, panels `#23272e`, soft lines `#2f343e`, accent `#f0603a`; links in a lighter coral, errors toward pink | As Classic | As Classic |

Color themes have the geometry of Classic. Each names eleven colors
(`ThemeColors`); `Palette::from_colors` derives all others and moves texts and signs
toward black or white until they reach a contrast of 4.5 and 3, for built-in and
imported themes alike. Whether a theme is dark or light follows from its background.
Users can make, import and export themes as JSON; they live in the settings
(`CapturePreferences::themes`).

Classic is the startup and settings fallback, also for retired or unknown saved
values; an explicit Shotlet, Dark or Oldschool choice remains that appearance. All
options share the same capture, history, editor and output behavior. UI appearance
never changes annotation colors, masks or exported pixels.

## Structure

- Capture bar above every page except Settings: one tile per way to capture, the main one
  wider and in the accent color. A narrow window leaves out the last tiles, a low one shows
  them as one line. The ⋯ menu always has every way to capture. A right click on a tile has
  what applies to that way alone: delay, own result, own destination and its shortcut.
  Below the tiles are the switches for what happens after every capture.
- Left column (196px): the pages, tools that start with one click, More tools, and Sharing
  with its menus that open beside their entry. Folder and Settings stay at the bottom.
  Where bars and column have the same color, no line divides them.
- The column, the capture tiles and the page are parts of their own (`workspace/part.rs`):
  pointing at one leaves the others as drawn. With a screen reader active all are drawn,
  because it gets its entries only from drawing.
- Simple first, everything reachable: common actions are visible, rarer ones are one menu,
  right click, shortcut or command search away. Nothing is only in the simple view.
- Command search (Ctrl+K) lists every command with its shortcut. Menus, search and
  keyboard run the same `Cmd` list, so a command is added once in `commands.rs`.
- The status bar has the app version and updates on the left, the latest result and the save
  folder on the right, in every appearance. The title bar has the command search in the middle and a bug button that opens
  the issue list.
  An update opens one dialog per version, then stays as a hint beside the version.
- Capture overlay: the frozen image dims outside the target. A click takes the
  outlined window, the control inside it (Windows) or the display, a drag takes an
  area. Size label and pixel magnifier follow the pointer; the wheel zooms the
  magnifier. Shift draws a square, Space moves the area while dragging or takes the
  display, arrow keys move by a pixel. Right-click steps back; Escape cancels.
- Tray menu: the system's own menu, from one list for every system
  (`app-core/src/tray_menu.rs`). The default action is bold, Windows and macOS show the
  shortcuts, rarer captures and tools are submenus, and what is impossible is disabled.
  Stop and Pause come first while recording.
- Editor: one icon row for tools and history, one row with options of the current
  tool or selected mark. Tools of one kind (shapes, lines, covering) share a place in the
  first row, which shows the last used one; the second row offers the others. Widths are
  drawn as strokes, and an own color is mixed in a panel below the rows. On a frozen capture the outputs sit beside the selection
  and all chrome hides while dragging. In a window of its own the rows are a flat bar over the
  full width with the outputs at the right; the footer has orientation, size and zoom.
- Images is the home page: search, filter and Add above a picture grid by days, and a
  detail panel for the chosen image that stays in view while the grid scrolls. Below 620px
  of content width the panel is the first row of the list. Older images are read while
  scrolling, up to 2000; only pictures near the screen stay in memory (20, or what fits). A click chooses, a double click edits,
  a right click or ⋯ shows everything else. Arrow keys, Enter, Ctrl+C and Delete work
  on the grid. An unsaved latest capture is the first card and is marked "Not saved".
- While nothing is saved, the latest capture fills the page. It says that the image is only
  in memory and offers to save every screenshot from then on.
- Cards have no box: a cropped picture with text below, and a ring around the chosen one.
  A card says what it shows: program and window title when known, otherwise the time.
  Format, size and file name are in the detail panel. Recordings show format and length;
  they open in the default app and offer no image tools. An upload reports its progress
  on the card it belongs to, and "Upload failed" stays there until the next attempt.
- Removing an image offers Undo for nine seconds, with the entry's old place and tags.
- Tags sit below the chosen image, each with its own remove button. Trim, convert and
  background dialogs show a preview and always save a new file.
- Text stays English in code and is translated only where it is shown (`tr`).
- Selection actions appear only with a selection. Running uploads, exports and
  countdowns show a banner that can be canceled.
- Secondary pages (exact region, upload history) have a way back to Images.
- Settings fill the window: General, Capture, Files, Shortcuts, Uploads, System,
  with one search over all of them. The side column has the width and the entries of the one in
  the main window, with the way back above the search. Each group is one card below its title,
  without lines between the rows, and cards end after 760 px. Some appearances are small pictures, a menu
  has all. A choice applies at once, a number with Enter or when its field is left. Only the
  patterns for file names have a Save button, because their example is checked first.
- Menus list only commands that work. Unavailable ones are disabled, not hidden.
- `Palette.capture` marks selections, chosen tools and active filters.

## Components, tokens and interaction

The controls are the app's own, in `crates/app-ui/src/ui`: Settings, Command, Popover,
PopupMenu, Dialog, Notification, Tooltip, Button, Switch, Input, Checkbox, RadioGroup,
Slider, Progress, Empty, StatusBar, Kbd, Icon and TitleBar. Use them for application
commands, forms and the window caption, and add a new one only when the app needs it.
Behavior without looks comes from `gpui-base`: text input, focus order, keys and the roles
for screen readers. Every native window mounts its Root. Decorated windows use `TitleBar::window_options()` so the caption follows
the appearance. Capture overlays stay undecorated. On Windows the tray popup and other process-owned `HMENU` menus opt into
native dark or light mode with the appearance. Explorer jump
lists still follow the system. The application retains
explicit typed access to the content inside that Root for native lifecycle jobs.

`ui/tokens.rs` is the one place for colors, distances, text sizes, corners, control
sizes, durations and curves. It uses plain numbers (hex colors, rem, px, milliseconds,
`cubic-bezier`); the website reads its color themes from this file while it is built. `ui/theme.rs` turns the chosen palette
into what GPUI draws with and hands it to `gpui-base`; `theme.rs` keeps the choice.
Appearances and themes are app preferences; annotation colors are document data.
The controls are set up only when a UI window is needed, preserving resident startup readiness. Optional script, speech,
syntax and profiling runtimes are not enabled.

The custom image canvas, annotation metadata and pre-insert-bounded source-label
editor remain domain code. Label raster fonts are independent of UI appearance.
Every control shows when it is hovered, pressed, focused by keyboard and disabled. Buttons
change their fill, boxes and switches react together with their label, and fields lift their border.
Keyboard focus adds a colored border and a soft 3px band; a mouse press does not. Movement
is short (120–280 ms), runs only while something visibly changes, and follows the
system's "reduce motion".

Search uses retained input state, admits at most 512 UTF-8 bytes and releases
its input/subscription when the page closes. Menus dispatch revision-scoped
commands so a stale popup cannot affect a newly loaded page.

Use native relative spacing and component sizes, readable type, visible focus
and selected state. Keep copy/save/upload outcomes independent and truthful.
Navigation does not trigger capture, clipboard output or uploads. Preserve worker
ownership, cancellation, paged data and in-memory pixels. No webview, remote asset,
JavaScript engine, extra worker pool or permanent timer is introduced.

## Window sizes

The shell opens at 1060×760 and supports 680×480. Content keeps its natural height
and scrolls, while complete controls wrap. The standalone editor retains its
760×400 minimum; its toolbar wraps. This desktop app does not claim
mobile support.
