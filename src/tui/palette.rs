use crate::config::Ui;
use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Copy)]
pub struct Palette {
    pub base: Style,
    pub accent: Style,
    pub secondary: Style,
    pub muted: Style,
    pub warning: Style,
    pub error: Style,
    pub border: Style,
    pub selected: Style,
    pub ascii: bool,
}

impl Palette {
    pub fn new(ui: &Ui) -> Self {
        let ascii = ui.border == "ascii" || std::env::var("TERM").is_ok_and(|s| s == "dumb");
        let light = ui.theme == "light";
        let auto = match std::env::var("COLORTERM").as_deref() {
            Ok("truecolor" | "24bit") => "truecolor",
            _ if cfg!(windows) && std::env::var_os("WT_SESSION").is_some() => "truecolor",
            _ if std::env::var("TERM").is_ok_and(|s| s.contains("256color")) => "256",
            _ => "16",
        };
        let depth = if ui.color == "auto" { auto } else { &ui.color };
        let bold = Modifier::BOLD;
        if ui.theme == "mono" || depth == "mono" || std::env::var_os("NO_COLOR").is_some() {
            let base = Style::default();
            let accent = base.add_modifier(bold);
            return Self {
                base,
                accent,
                secondary: accent,
                muted: base,
                warning: accent,
                error: accent,
                border: base,
                selected: accent.add_modifier(Modifier::REVERSED),
                ascii,
            };
        }
        use Color::*;
        let [bg, fg, green, cyan, gray, yellow, red, line] = match (depth, light) {
            ("truecolor", false) => [
                Rgb(15, 23, 42),
                Rgb(248, 250, 252),
                Rgb(34, 197, 94),
                Rgb(103, 232, 249),
                Rgb(148, 163, 184),
                Rgb(251, 191, 36),
                Rgb(251, 113, 133),
                Rgb(100, 116, 139),
            ],
            ("truecolor", true) => [
                Rgb(248, 250, 252),
                Rgb(15, 23, 42),
                Rgb(22, 101, 52),
                Rgb(21, 94, 117),
                Rgb(71, 85, 105),
                Rgb(146, 64, 14),
                Rgb(185, 28, 28),
                Rgb(100, 116, 139),
            ],
            ("256", false) => [233, 255, 41, 87, 146, 221, 210, 66].map(Indexed),
            ("256", true) => [255, 233, 22, 24, 239, 94, 124, 66].map(Indexed),
            (_, true) => [White, Black, Green, Blue, DarkGray, Magenta, Red, DarkGray],
            (_, false) => [
                Black,
                White,
                LightGreen,
                LightCyan,
                Gray,
                LightYellow,
                LightRed,
                DarkGray,
            ],
        };
        let base = Style::default().bg(bg).fg(fg);
        Self {
            base,
            accent: base.fg(green).add_modifier(bold),
            secondary: base.fg(cyan),
            muted: base.fg(gray),
            warning: base.fg(yellow),
            error: base.fg(red).add_modifier(bold),
            border: base.fg(line),
            selected: base.fg(bg).bg(green).add_modifier(bold),
            ascii,
        }
    }
}
