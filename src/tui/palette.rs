use crate::config::Ui;
use ratatui::style::{Color, Modifier, Style};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
struct Wave {
    light: bool,
    phase: f32,
    glow: f32,
}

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
    shadow: Option<Style>,
    pub periods: [Style; 3],
    pub series: [Style; 4],
    models: &'static [Color],
    pub ascii: bool,
    wave: Option<Wave>,
}

// Match the Overview and Trend legends. Keep all 16 indexed swatches distinct.
const DARK_MODELS: [Color; 16] = [
    Color::from_u32(0x7BB1FF),
    Color::from_u32(0xBC9BFF),
    Color::from_u32(0xC2F677),
    Color::from_u32(0xA9EBFF),
    Color::from_u32(0xFFB27D),
    Color::from_u32(0xF58FC2),
    Color::from_u32(0x57D9B3),
    Color::from_u32(0xFFD372),
    Color::from_u32(0x9295FF),
    Color::from_u32(0xE7B5FF),
    Color::from_u32(0x99CC68),
    Color::from_u32(0x46C2ED),
    Color::from_u32(0xFF928C),
    Color::from_u32(0xE58CEC),
    Color::from_u32(0x98E2C9),
    Color::from_u32(0xE5C98A),
];
const LIGHT_MODELS: [Color; 16] = [
    Color::from_u32(0x204DA3),
    Color::from_u32(0x5834A7),
    Color::from_u32(0x385D03),
    Color::from_u32(0x075269),
    Color::from_u32(0x984512),
    Color::from_u32(0x9B2E68),
    Color::from_u32(0x006553),
    Color::from_u32(0x805000),
    Color::from_u32(0x4049B6),
    Color::from_u32(0x78368A),
    Color::from_u32(0x516A1E),
    Color::from_u32(0x006189),
    Color::from_u32(0xA33336),
    Color::from_u32(0x933D96),
    Color::from_u32(0x27654B),
    Color::from_u32(0x70541F),
];
const DARK_INDEXED: [Color; 16] = [
    Color::Indexed(111),
    Color::Indexed(141),
    Color::Indexed(156),
    Color::Indexed(153),
    Color::Indexed(216),
    Color::Indexed(211),
    Color::Indexed(79),
    Color::Indexed(221),
    Color::Indexed(105),
    Color::Indexed(183),
    Color::Indexed(113),
    Color::Indexed(75),
    Color::Indexed(210),
    Color::Indexed(177),
    Color::Indexed(116),
    Color::Indexed(186),
];
const LIGHT_INDEXED: [Color; 16] = [
    Color::Indexed(25),
    Color::Indexed(61),
    Color::Indexed(58),
    Color::Indexed(23),
    Color::Indexed(94),
    Color::Indexed(89),
    Color::Indexed(29),
    Color::Indexed(130),
    Color::Indexed(62),
    Color::Indexed(96),
    Color::Indexed(64),
    Color::Indexed(24),
    Color::Indexed(131),
    Color::Indexed(97),
    Color::Indexed(59),
    Color::Indexed(100),
];

impl Palette {
    pub fn new(ui: &Ui) -> Self {
        Self::with_native_color(ui, false)
    }

    pub fn with_native_color(ui: &Ui, native: bool) -> Self {
        let ascii = ui.border == "ascii" || std::env::var("TERM").is_ok_and(|s| s == "dumb");
        let auto = if native {
            "truecolor"
        } else {
            match std::env::var("COLORTERM").as_deref() {
                Ok("truecolor" | "24bit") => "truecolor",
                _ if cfg!(windows) && std::env::var_os("WT_SESSION").is_some() => "truecolor",
                _ if std::env::var("TERM").is_ok_and(|s| s.contains("256color")) => "256",
                _ => "16",
            }
        };
        let depth = if ui.color == "auto" { auto } else { &ui.color };
        Self::resolved(ui, ascii, depth, std::env::var_os("NO_COLOR").is_some())
    }

    pub(super) fn resolved(ui: &Ui, ascii: bool, depth: &str, no_color: bool) -> Self {
        let light = ui.theme == "light";
        let bold = Modifier::BOLD;
        if ui.theme == "mono" || depth == "mono" || no_color {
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
                models: &[],
                ascii,
                wave: None,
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
            models: match (depth, light) {
                ("truecolor", false) => &DARK_MODELS,
                ("truecolor", true) => &LIGHT_MODELS,
                ("256", false) => &DARK_INDEXED,
                ("256", true) => &LIGHT_INDEXED,
                _ => &[],
            },
            ascii,
            wave: (!ascii && matches!(depth, "truecolor" | "256")).then_some(Wave {
                light,
                phase: 0.0,
                glow: 0.0,
            }),
        }
    }

    /// Zero-based usage rank. Reserve the neutral tone for Other and overflow.
    pub fn model(&self, rank: usize) -> Style {
        if rank >= 16 {
            return self.muted;
        }
        match self.models.get(rank) {
            Some(&color) => self.base.fg(color),
            None => self.series[rank % self.series.len()],
        }
    }

    // U+25AA occupies one cell in Japanese Windows consoles, where U+25A0 takes two.
    pub fn model_marker(&self) -> &'static str {
        if self.ascii { "#" } else { "▪" }
    }

    pub fn can_animate(&self) -> bool {
        self.wave.is_some()
    }

    pub fn at_depth(mut self, z: f32) -> Self {
        if let Some(wave) = &mut self.wave {
            // Keep the violet and cyan ends in place. Only a small highlight travels.
            wave.phase = z * 0.16;
            wave.glow = z;
        }
        self
    }

    pub fn logo_shadow(&self) -> Option<Style> {
        let shadow = self.shadow?;
        let Some(wave) = self.wave else {
            return Some(shadow);
        };
        let color = match shadow.fg? {
            Color::Rgb(r, g, b) => {
                let strength = if wave.light { -10.0 } else { 10.0 } * wave.glow;
                let [r, g, b] = [r, g, b].map(|v| (v as f32 + strength).round() as u8);
                Color::Rgb(r, g, b)
            }
            Color::Indexed(_) if wave.glow >= 0.55 => {
                Color::Indexed(if wave.light { 146 } else { 61 })
            }
            c => c,
        };
        Some(shadow.fg(color))
    }

    pub fn logo_at(&self, row: usize, column: f32) -> Style {
        let style = self.logo[row.min(self.logo.len() - 1)];
        let Some(wave) = self.wave else {
            return style;
        };
        let hue = (column * 0.75 * TAU - wave.phase).cos();
        let shade = 1.0 - row as f32 + wave.glow;
        if let Some(Color::Indexed(_)) = style.fg {
            let ramp = if wave.light {
                [55, 61, 25, 24, 23]
            } else {
                [141, 105, 111, 117, 123]
            };
            let step = (2.0 - 2.0 * hue + 0.12 * shade).round().clamp(0.0, 4.0) as usize;
            return style.fg(Color::Indexed(ramp[step]));
        }
        let [violet, blue, cyan] = if wave.light {
            [[93., 53., 184.], [34., 74., 176.], [6., 95., 120.]]
        } else {
            [[193., 145., 255.], [119., 165., 255.], [91., 225., 253.]]
        };
        let end = if hue > 0.0 { violet } else { cyan };
        let [r, g, b] = std::array::from_fn(|i| {
            (blue[i] + (end[i] - blue[i]) * hue.abs() + 7.0 * shade).round() as u8
        });
        style.fg(Color::Rgb(r, g, b))
    }
}

// Mix fractional edge coverage only. Solid dots keep the exact palette entry.
pub(super) fn tint(base: Style, under: Option<Style>, over: Style, amount: f32) -> Option<Style> {
    if amount <= 0.025 {
        return under;
    }
    if amount >= 0.975 {
        return Some(over);
    }
    let bg = under.and_then(|s| s.fg).or(base.bg)?;
    let fg = over.fg?;
    let (a, b) = (rgb(bg), rgb(fg));
    let [r, g, b] =
        [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * amount).round() as u8);
    let color = if matches!(fg, Color::Indexed(_)) {
        // Restrict interpolation to the logo's cool ramp. Rounding each channel
        // separately can introduce black, green and purple speckles on dark edges.
        let ramp: &[u8] = if base.bg == Some(Color::Indexed(255)) {
            &[
                255, 189, 188, 153, 152, 147, 146, 145, 110, 109, 104, 103, 67, 66, 60, 61, 55, 25,
                24, 23,
            ]
        } else {
            &[
                234, 236, 238, 240, 60, 61, 62, 67, 68, 73, 74, 80, 104, 105, 110, 111, 116, 117,
                123, 141,
            ]
        };
        let distance = |index: &&u8| {
            let c = rgb(Color::Indexed(**index));
            [r, g, b]
                .into_iter()
                .zip(c)
                .map(|(a, b)| (i32::from(a) - i32::from(b)).pow(2))
                .sum::<i32>()
        };
        Color::Indexed(*ramp.iter().min_by_key(distance).unwrap())
    } else {
        Color::Rgb(r, g, b)
    };
    (Some(color) != base.bg).then(|| base.fg(color))
}

fn rgb(color: Color) -> [u8; 3] {
    match color {
        Color::Rgb(r, g, b) => [r, g, b],
        Color::Indexed(v @ 232..) => [8 + (v - 232) * 10; 3],
        Color::Indexed(v @ 16..) => {
            let i = v - 16;
            [i / 36, i / 6 % 6, i % 6].map(|n| if n == 0 { 0 } else { 55 + 40 * n })
        }
        _ => unreachable!("logo motion needs truecolor or an indexed palette"),
    }
}
