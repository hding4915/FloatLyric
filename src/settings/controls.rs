//! The drawn controls: what each one is (`Id`), how it looks (`Draw`), and where it sits (`Item`).

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Id {
    Tab(usize),
    Toggle(Tg),
    Choice(Ch),
    Slider(Sl),
    Btn(B),
    Hotkey(usize),
    ClearHotkey(usize),
    Line(usize),
    Edit(Ed),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Tg {
    ShowBar,
    Locked,
    HideWhenPaused,
    AnyPlayer,
    StartWithWindows,
    Traditional,
    WordHighlight,
    NetEase,
    NetEaseWordTiming,
    TapUndoRewinds,
    TapFromStart,
    CheckUpdates,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Ch {
    Theme,
    Language,
    Font,
    MaxLines,
    ExtractorModel,
    ExtractorDevice,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Sl {
    FontSize,
    Opacity,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Drag {
    Slider(Sl),
    Scrollbar { offset: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum B {
    LyricsFolder,
    Extractor,
    ClearExtractor,
    OpenConfig,
    NextCandidate,
    SearchWeb,
    Generate,
    Revert,
    Save,
    Offset(i64),
    Shift(i64),
    Apply,
    Cancel,
    StartTap,
    Undo,
    TapLine,
    Leave,
    ResetHotkeys,
    CheckUpdates,
    InstallUpdate,
    RestartApp,
    OpenGitHub,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Ed {
    Editor,
    Seconds,
    Colour,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum St {
    Body,
    Bold,
    Heading,
    Big,
    Small,
    Dim,
    Mono,
    MonoHi,
    Warn,
    Hi,
    WrapDim,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Draw {
    Panel,
    FieldBox,
    Rule,
    Text(String, St, Align),
    Toggle(bool),
    Button(String, bool, bool),
    Field(String, bool),
    Slider(f32),
    Chip(String, bool),
    Swatch([f32; 3]),
    Nav(String, String, bool, bool),
    Selected,
    Progress(f32),
    Edit,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Item {
    pub(super) rect: D2D_RECT_F,
    pub(super) id: Option<Id>,
    pub(super) draw: Draw,
}

pub(super) fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

pub(super) fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
