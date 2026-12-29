//! Icons embedded in the program, and the element that draws them.
//!
//! The drawings are Lucide icons (ISC and MIT, see `assets/icons/LICENSE-LUCIDE`),
//! except the logo of the app.
use super::{Sizable, Size};
use gpui::{
    App, Hsla, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Transformation,
    Window, prelude::FluentBuilder as _, svg,
};

macro_rules! icons {
    ($($(#[$when:meta])* $name:ident => $file:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum IconName {
            $($(#[$when])* $name,)*
        }

        impl IconName {
            #[cfg(test)]
            pub const ALL: &[Self] = &[$($(#[$when])* Self::$name,)*];

            pub const fn path(self) -> &'static str {
                match self {
                    $($(#[$when])* Self::$name => concat!("icons/", $file, ".svg"),)*
                }
            }
        }

        /// The path every icon is loaded by, with its drawing.
        pub(crate) const EMBEDDED: &[(&str, &[u8])] = &[$($(#[$when])* (
            concat!("icons/", $file, ".svg"),
            include_bytes!(concat!("../../assets/icons/", $file, ".svg")),
        ),)*];
    };
}

icons! {
    AppWindow => "app-window",
    ArrowDown => "arrow-down",
    ArrowLeft => "arrow-left",
    ArrowUpDown => "arrow-up-down",
    ArrowUpRight => "arrow-up-right",
    Bold => "bold",
    BringToFront => "bring-to-front",
    Bug => "bug",
    Camera => "camera",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    Circle => "circle",
    CircleCheck => "circle-check",
    CircleX => "circle-x",
    ClipboardPaste => "clipboard-paste",
    Clock => "clock",
    Close => "close",
    Copy => "copy",
    CopyPlus => "copy-plus",
    Crop => "crop",
    #[cfg(target_os = "windows")] // Extra shortcuts exist only there.
    Delete => "delete",
    Droplet => "droplet",
    Ellipsis => "ellipsis",
    Eye => "eye",
    EyeOff => "eye-off",
    FlipHorizontal2 => "flip-horizontal-2",
    FlipVertical2 => "flip-vertical-2",
    Focus => "focus",
    FoldVertical => "fold-vertical",
    Folder => "folder",
    FolderOpen => "folder-open",
    Grid2x2 => "grid-2x2",
    Highlighter => "highlighter",
    Image => "image",
    ImagePlus => "image-plus",
    Italic => "italic",
    Keyboard => "keyboard",
    Library => "library",
    ListChecks => "list-checks",
    ListOrdered => "list-ordered",
    ListRestart => "list-restart",
    LoaderCircle => "loader-circle",
    LogOut => "log-out",
    Maximize => "maximize",
    MessageSquare => "message-square",
    Minus => "minus",
    Monitor => "monitor",
    MousePointer => "mouse-pointer",
    Palette => "palette",
    Pencil => "pencil",
    Pin => "pin",
    Pipette => "pipette",
    Plus => "plus",
    QrCode => "qr-code",
    Redo2 => "redo-2",
    RefreshCw => "refresh-cw",
    RotateCcw => "rotate-ccw",
    RotateCw => "rotate-cw",
    Ruler => "ruler",
    Save => "save",
    SaveAll => "save-all",
    ScanText => "scan-text",
    Search => "search",
    SendToBack => "send-to-back",
    Server => "server",
    Settings => "settings",
    Shield => "shield",
    Shotlet => "shotlet",
    Square => "square",
    TextCursorInput => "text-cursor-input",
    Timer => "timer",
    Trash => "trash",
    TriangleAlert => "triangle-alert",
    Type => "type",
    Undo2 => "undo-2",
    Upload => "upload",
    Video => "video",
    WindowClose => "window-close",
    WindowMaximize => "window-maximize",
    WindowMinimize => "window-minimize",
    WindowRestore => "window-restore",
    Wrench => "wrench",
    ZoomIn => "zoom-in",
    ZoomOut => "zoom-out",
}

/// A one-color drawing. It takes the text color and size around it by default.
#[derive(Clone, IntoElement)]
pub struct Icon {
    name: IconName,
    style: StyleRefinement,
    color: Option<Hsla>,
    size: Option<Size>,
    transformation: Option<Transformation>,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            style: StyleRefinement::default(),
            color: None,
            size: None,
            transformation: None,
        }
    }

    pub fn transform(mut self, transformation: Transformation) -> Self {
        self.transformation = Some(transformation);
        self
    }

    pub(super) fn has_size(&self) -> bool {
        self.size.is_some() || self.style.size.width.is_some() || self.style.size.height.is_some()
    }
}

impl From<IconName> for Icon {
    fn from(name: IconName) -> Self {
        Self::new(name)
    }
}

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }

    fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl Sizable for Icon {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = Some(size.into());
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let text = window.text_style();
        let has_size = self.style.size.width.is_some() || self.style.size.height.is_some();
        let mut icon = svg();
        *icon.style() = self.style;
        icon.flex_shrink_0()
            .path(SharedString::new_static(self.name.path()))
            .text_color(self.color.unwrap_or(text.color))
            .when(!has_size, |icon| icon.size(text.font_size.to_pixels(window.rem_size())))
            .when_some(self.size, |icon, size| match size {
                Size::Exact(size) => icon.size(size),
                Size::XSmall => icon.size_3(),
                Size::Small => icon.size_3p5(),
                Size::Medium => icon.size_4(),
            })
            .when_some(self.transformation, |icon, change| icon.with_transformation(change))
    }
}
