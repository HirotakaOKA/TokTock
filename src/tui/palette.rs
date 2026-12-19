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
    pub key: Style,
    pub logo: [Style; 4],
    pub shadow: Option<Style>,
    pub periods: [Style; 3],
    pub series: [Style; 4],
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
                key: accent,
                logo: [accent; 4],
                shadow: None,
                periods: [accent; 3],
                series: [accent; 4],
                ascii,
            };
        }
        use Color::*;
        let [
            bg,
            fg,
            blue,
            violet,
            cyan,
            lime,
            gray,
            gold,
            coral,
            line,
            panel,
        ] = match (depth, light) {
            ("truecolor", false) => [
                Rgb(21, 19, 41),
                Rgb(243, 241, 255),
                Rgb(123, 177, 255),
                Rgb(188, 155, 255),
                Rgb(169, 235, 255),
                Rgb(194, 246, 119),
                Rgb(178, 175, 211),
                Rgb(255, 211, 114),
                Rgb(255, 137, 128),
                Rgb(114, 104, 203),
                Rgb(35, 30, 68),
            ],
            ("truecolor", true) => [
                Rgb(248, 247, 255),
                Rgb(26, 20, 52),
                Rgb(32, 77, 163),
                Rgb(88, 52, 167),
                Rgb(7, 82, 105),
                Rgb(56, 93, 3),
                Rgb(77, 72, 104),
                Rgb(140, 62, 2),
                Rgb(171, 34, 44),
                Rgb(117, 102, 176),
                Rgb(234, 231, 254),
            ],
            ("256", false) => [234, 255, 111, 183, 159, 155, 146, 221, 210, 98, 235].map(Indexed),
            ("256", true) => [255, 234, 25, 54, 23, 22, 239, 94, 124, 97, 254].map(Indexed),
            (_, true) => [
                White, Black, Blue, Magenta, Blue, Green, DarkGray, Red, Red, Blue, White,
            ],
            (_, false) => [
                Black,
                White,
                LightBlue,
                LightMagenta,
                LightCyan,
                LightGreen,
                Gray,
                LightYellow,
                LightRed,
                LightBlue,
                Black,
            ],
        };
        let base = Style::default().bg(bg).fg(fg);
        let (gradient, shade) = match (depth, light) {
            ("truecolor", false) => (
                [
                    Rgb(186, 184, 255),
                    Rgb(168, 165, 255),
                    Rgb(150, 148, 255),
                    Rgb(132, 134, 255),
                ],
                Rgb(66, 60, 120),
            ),
            ("truecolor", true) => (
                [
                    Rgb(102, 81, 203),
                    Rgb(86, 69, 188),
                    Rgb(72, 57, 169),
                    Rgb(56, 45, 147),
                ],
                Rgb(198, 190, 239),
            ),
            ("256", false) => ([147, 141, 105, 99].map(Indexed), Indexed(60)),
            ("256", true) => ([62, 61, 55, 54].map(Indexed), Indexed(147)),
            _ => (
                [blue, blue, violet, violet],
                if light { Gray } else { Blue },
            ),
        };
        Self {
            base,
            accent: base.fg(lime).add_modifier(bold),
            secondary: base.fg(cyan),
            muted: base.fg(gray),
            warning: base.fg(gold),
            error: base.fg(coral).add_modifier(bold),
            border: base.fg(line),
            selected: base.fg(bg).bg(cyan).add_modifier(bold),
            key: base.fg(gold).add_modifier(bold),
            logo: gradient.map(|color| base.fg(color)),
            shadow: Some(base.fg(shade)),
            periods: [lime, blue, violet].map(|color| base.fg(color).bg(panel)),
            series: [blue, violet, lime, cyan].map(|color| base.fg(color)),
            ascii,
        }
    }
}
