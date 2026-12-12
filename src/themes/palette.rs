//! Built-in color themes and terminal color capability handling.

use crate::config::{ColorMode, CustomThemeConfig};
use crate::domain::{NodeColor, Rgb};
use ratatui::style::Color;
use std::env;

/// Terminal color fidelity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorCapability {
    TrueColor,
    Ansi256,
    Ansi16,
}

impl ColorCapability {
    pub fn detect(mode: ColorMode) -> Self {
        match mode {
            ColorMode::TrueColor => return Self::TrueColor,
            ColorMode::Ansi256 => return Self::Ansi256,
            ColorMode::Ansi16 => return Self::Ansi16,
            ColorMode::Auto => {}
        }
        let colorterm = env::var("COLORTERM").unwrap_or_default().to_lowercase();
        let term = env::var("TERM").unwrap_or_default().to_lowercase();
        if colorterm.contains("truecolor") || colorterm.contains("24bit") {
            Self::TrueColor
        } else if term.contains("256color") || term.contains("kitty") || term.contains("wezterm") {
            Self::Ansi256
        } else {
            Self::Ansi16
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ColorCapability::TrueColor => "truecolor",
            ColorCapability::Ansi256 => "256-color",
            ColorCapability::Ansi16 => "16-color",
        }
    }
}

/// Convert an RGB color into a Ratatui color for the given capability.
pub fn to_tui(color: Rgb, capability: ColorCapability) -> Color {
    match capability {
        ColorCapability::TrueColor => Color::Rgb(color.r, color.g, color.b),
        ColorCapability::Ansi256 => Color::Indexed(rgb_to_ansi256(color)),
        ColorCapability::Ansi16 => ansi16_color(color),
    }
}

fn rgb_to_ansi256(color: Rgb) -> u8 {
    let cube = [0u8, 95, 135, 175, 215, 255];
    let nearest = |value: u8| -> usize {
        let mut best = 0usize;
        let mut best_distance = u32::MAX;
        for (index, candidate) in cube.iter().enumerate() {
            let distance = (i32::from(value) - i32::from(*candidate)).unsigned_abs();
            if distance < best_distance {
                best_distance = distance;
                best = index;
            }
        }
        best
    };
    let r = nearest(color.r);
    let g = nearest(color.g);
    let b = nearest(color.b);
    let cube_index = 16 + 36 * r as u8 + 6 * g as u8 + b as u8;
    let cube_rgb = Rgb::new(cube[r], cube[g], cube[b]);

    // Grayscale ramp 232..255.
    let gray_level = ((u16::from(color.r) + u16::from(color.g) + u16::from(color.b)) / 3) as u8;
    let gray_slot = if gray_level <= 8 {
        0u8
    } else if gray_level >= 238 {
        23
    } else {
        ((gray_level - 8) / 10).min(23)
    };
    let gray_value = 8 + gray_slot * 10;
    let gray_rgb = Rgb::new(gray_value, gray_value, gray_value);

    let distance = |a: Rgb, b: Rgb| -> u32 {
        let dr = i32::from(a.r) - i32::from(b.r);
        let dg = i32::from(a.g) - i32::from(b.g);
        let db = i32::from(a.b) - i32::from(b.b);
        (dr * dr + dg * dg + db * db) as u32
    };
    if distance(color, gray_rgb) < distance(color, cube_rgb) {
        232 + gray_slot
    } else {
        cube_index
    }
}

fn ansi16_color(color: Rgb) -> Color {
    const ANSI: [(&Rgb, Color); 16] = [
        (&Rgb::new(0, 0, 0), Color::Black),
        (&Rgb::new(128, 0, 0), Color::Red),
        (&Rgb::new(0, 128, 0), Color::Green),
        (&Rgb::new(128, 128, 0), Color::Yellow),
        (&Rgb::new(0, 0, 128), Color::Blue),
        (&Rgb::new(128, 0, 128), Color::Magenta),
        (&Rgb::new(0, 128, 128), Color::Cyan),
        (&Rgb::new(192, 192, 192), Color::Gray),
        (&Rgb::new(128, 128, 128), Color::DarkGray),
        (&Rgb::new(255, 0, 0), Color::LightRed),
        (&Rgb::new(0, 255, 0), Color::LightGreen),
        (&Rgb::new(255, 255, 0), Color::LightYellow),
        (&Rgb::new(0, 0, 255), Color::LightBlue),
        (&Rgb::new(255, 0, 255), Color::LightMagenta),
        (&Rgb::new(0, 255, 255), Color::LightCyan),
        (&Rgb::new(255, 255, 255), Color::White),
    ];
    let mut best = Color::Reset;
    let mut best_distance = u32::MAX;
    for (candidate, terminal) in ANSI {
        let dr = i32::from(color.r) - i32::from(candidate.r);
        let dg = i32::from(color.g) - i32::from(candidate.g);
        let db = i32::from(color.b) - i32::from(candidate.b);
        let distance = (dr * dr + dg * dg + db * db) as u32;
        if distance < best_distance {
            best_distance = distance;
            best = terminal;
        }
    }
    best
}

/// A named palette theme. Colors are sRGB so the same theme can drive both
/// terminal output and standalone SVG export.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub terminal: bool,
    pub background: Rgb,
    pub surface: Rgb,
    pub surface_alt: Rgb,
    pub foreground: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub selection: Rgb,
    pub selection_bg: Rgb,
    pub border: Rgb,
    pub root: Rgb,
    pub connection: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub danger: Rgb,
    pub palette: Vec<Rgb>,
}

impl Theme {
    pub fn all_names() -> &'static [&'static str] {
        &[
            "catppuccin",
            "dracula",
            "nord",
            "gruvbox",
            "dark",
            "light",
            "terminal",
        ]
    }

    pub fn builtin(name: &str) -> Option<Theme> {
        let key = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
        match key.as_str() {
            "catppuccin" | "catppuccin-mocha" | "mocha" | "default" => Some(Self::catppuccin()),
            "dracula" => Some(Self::dracula()),
            "nord" => Some(Self::nord()),
            "gruvbox" | "gruvbox-dark" => Some(Self::gruvbox()),
            "dark" | "midnight" => Some(Self::dark()),
            "light" | "day" => Some(Self::light()),
            "terminal" | "ansi" => Some(Self::terminal()),
            _ => None,
        }
    }

    pub fn display_name(name: &str) -> String {
        match name.to_ascii_lowercase().as_str() {
            "catppuccin" => "Catppuccin".into(),
            "dracula" => "Dracula".into(),
            "nord" => "Nord".into(),
            "gruvbox" => "Gruvbox".into(),
            "dark" => "Dark".into(),
            "light" => "Light".into(),
            "terminal" => "Terminal".into(),
            "custom" => "Custom".into(),
            other => other.to_string(),
        }
    }

    /// Resolve a configured theme. Unknown names fall back to Catppuccin and
    /// emit a human-readable warning.
    pub fn resolve(requested: &str, custom: Option<&CustomThemeConfig>) -> (Theme, Vec<String>) {
        let mut warnings = Vec::new();
        let key = requested.trim().to_ascii_lowercase();
        let mut theme = if key == "custom" {
            let base_name = custom
                .and_then(|c| c.base.as_deref())
                .unwrap_or("catppuccin");
            Self::builtin(base_name).unwrap_or_else(|| {
                warnings.push(format!(
                    "custom theme base '{base_name}' is unknown; using Catppuccin"
                ));
                Self::catppuccin()
            })
        } else {
            match Self::builtin(&key) {
                Some(theme) => theme,
                None => {
                    warnings.push(format!("theme '{requested}' is unknown; using Catppuccin"));
                    Self::catppuccin()
                }
            }
        };
        if key == "custom" {
            if let Some(custom) = custom {
                if let Err(messages) = theme.apply_overrides(custom) {
                    warnings.extend(messages);
                }
                if custom.background.is_some() {
                    theme.dark = theme.background.luminance() < 150;
                }
                theme.name = "Custom".into();
            } else {
                warnings.push("theme is set to custom but [custom_theme] is missing".into());
                theme.name = "Custom".into();
            }
        }
        (theme, warnings)
    }

    fn apply_overrides(&mut self, custom: &CustomThemeConfig) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        let mut parse_into = |field: Option<&String>, target: &mut Rgb, label: &str| {
            if let Some(value) = field {
                match Rgb::parse_hex(value) {
                    Some(rgb) => *target = rgb,
                    None => errors.push(format!("invalid color for {label}: '{value}'")),
                }
            }
        };
        parse_into(
            custom.background.as_ref(),
            &mut self.background,
            "background",
        );
        parse_into(custom.surface.as_ref(), &mut self.surface, "surface");
        parse_into(
            custom.surface_alt.as_ref(),
            &mut self.surface_alt,
            "surface_alt",
        );
        parse_into(
            custom.foreground.as_ref(),
            &mut self.foreground,
            "foreground",
        );
        parse_into(custom.muted.as_ref(), &mut self.muted, "muted");
        parse_into(custom.accent.as_ref(), &mut self.accent, "accent");
        parse_into(custom.selection.as_ref(), &mut self.selection, "selection");
        parse_into(
            custom.selection_bg.as_ref(),
            &mut self.selection_bg,
            "selection_bg",
        );
        parse_into(custom.border.as_ref(), &mut self.border, "border");
        parse_into(custom.root.as_ref(), &mut self.root, "root");
        parse_into(
            custom.connection.as_ref(),
            &mut self.connection,
            "connection",
        );
        parse_into(custom.success.as_ref(), &mut self.success, "success");
        parse_into(custom.warning.as_ref(), &mut self.warning, "warning");
        parse_into(custom.danger.as_ref(), &mut self.danger, "danger");
        if !custom.palette.is_empty() {
            let mut palette = Vec::new();
            for (index, value) in custom.palette.iter().enumerate() {
                match Rgb::parse_hex(value) {
                    Some(rgb) => palette.push(rgb),
                    None => errors.push(format!("invalid color for palette[{index}]: '{value}'")),
                }
            }
            if !palette.is_empty() {
                self.palette = palette;
            }
        }
        // Keep enough palette colors for branch assignment.
        while self.palette.len() < 4 {
            self.palette.push(self.accent);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn catppuccin() -> Theme {
        Theme {
            name: "Catppuccin".into(),
            dark: true,
            terminal: false,
            background: Rgb::new(0x1e, 0x1e, 0x2e),
            surface: Rgb::new(0x18, 0x18, 0x25),
            surface_alt: Rgb::new(0x31, 0x32, 0x44),
            foreground: Rgb::new(0xcd, 0xd6, 0xf4),
            muted: Rgb::new(0x6c, 0x70, 0x86),
            accent: Rgb::new(0x89, 0xb4, 0xfa),
            selection: Rgb::new(0xf9, 0xe2, 0xaf),
            selection_bg: Rgb::new(0x45, 0x47, 0x5a),
            border: Rgb::new(0x58, 0x5b, 0x70),
            root: Rgb::new(0xf9, 0xe2, 0xaf),
            connection: Rgb::new(0x89, 0xb4, 0xfa),
            success: Rgb::new(0xa6, 0xe3, 0xa1),
            warning: Rgb::new(0xfa, 0xb3, 0x87),
            danger: Rgb::new(0xf3, 0x8b, 0xa8),
            palette: vec![
                Rgb::new(0x89, 0xb4, 0xfa),
                Rgb::new(0xa6, 0xe3, 0xa1),
                Rgb::new(0xfa, 0xb3, 0x87),
                Rgb::new(0xcb, 0xa6, 0xf7),
                Rgb::new(0x89, 0xdc, 0xeb),
                Rgb::new(0xf3, 0x8b, 0xa8),
                Rgb::new(0xf9, 0xe2, 0xaf),
                Rgb::new(0xb4, 0xbe, 0xfe),
            ],
        }
    }

    fn dracula() -> Theme {
        Theme {
            name: "Dracula".into(),
            dark: true,
            terminal: false,
            background: Rgb::new(0x28, 0x2a, 0x36),
            surface: Rgb::new(0x21, 0x22, 0x2c),
            surface_alt: Rgb::new(0x44, 0x47, 0x5a),
            foreground: Rgb::new(0xf8, 0xf8, 0xf2),
            muted: Rgb::new(0x62, 0x72, 0xa4),
            accent: Rgb::new(0xbd, 0x93, 0xf9),
            selection: Rgb::new(0x8b, 0xe9, 0xfd),
            selection_bg: Rgb::new(0x44, 0x47, 0x5a),
            border: Rgb::new(0x62, 0x72, 0xa4),
            root: Rgb::new(0xff, 0xb8, 0x6c),
            connection: Rgb::new(0x8b, 0xe9, 0xfd),
            success: Rgb::new(0x50, 0xfa, 0x7b),
            warning: Rgb::new(0xf1, 0xfa, 0x8c),
            danger: Rgb::new(0xff, 0x55, 0x55),
            palette: vec![
                Rgb::new(0x8b, 0xe9, 0xfd),
                Rgb::new(0x50, 0xfa, 0x7b),
                Rgb::new(0xff, 0xb8, 0x6c),
                Rgb::new(0xbd, 0x93, 0xf9),
                Rgb::new(0xff, 0x79, 0xc6),
                Rgb::new(0xff, 0x55, 0x55),
                Rgb::new(0xf1, 0xfa, 0x8c),
                Rgb::new(0xf8, 0xf8, 0xf2),
            ],
        }
    }

    fn nord() -> Theme {
        Theme {
            name: "Nord".into(),
            dark: true,
            terminal: false,
            background: Rgb::new(0x2e, 0x34, 0x40),
            surface: Rgb::new(0x3b, 0x42, 0x52),
            surface_alt: Rgb::new(0x43, 0x4c, 0x5e),
            foreground: Rgb::new(0xec, 0xef, 0xf4),
            muted: Rgb::new(0x7b, 0x88, 0xa1),
            accent: Rgb::new(0x88, 0xc0, 0xd0),
            selection: Rgb::new(0xeb, 0xcb, 0x8b),
            selection_bg: Rgb::new(0x4c, 0x56, 0x6a),
            border: Rgb::new(0x4c, 0x56, 0x6a),
            root: Rgb::new(0xeb, 0xcb, 0x8b),
            connection: Rgb::new(0x88, 0xc0, 0xd0),
            success: Rgb::new(0xa3, 0xbe, 0x8c),
            warning: Rgb::new(0xeb, 0xcb, 0x8b),
            danger: Rgb::new(0xbf, 0x61, 0x6a),
            palette: vec![
                Rgb::new(0x81, 0xa1, 0xc1),
                Rgb::new(0xa3, 0xbe, 0x8c),
                Rgb::new(0xd0, 0x87, 0x70),
                Rgb::new(0xb4, 0x8e, 0xad),
                Rgb::new(0x88, 0xc0, 0xd0),
                Rgb::new(0xbf, 0x61, 0x6a),
                Rgb::new(0xeb, 0xcb, 0x8b),
                Rgb::new(0x8f, 0xbc, 0xbb),
            ],
        }
    }

    fn gruvbox() -> Theme {
        Theme {
            name: "Gruvbox".into(),
            dark: true,
            terminal: false,
            background: Rgb::new(0x28, 0x28, 0x28),
            surface: Rgb::new(0x32, 0x30, 0x2f),
            surface_alt: Rgb::new(0x3c, 0x38, 0x36),
            foreground: Rgb::new(0xeb, 0xdb, 0xb2),
            muted: Rgb::new(0x92, 0x83, 0x74),
            accent: Rgb::new(0x83, 0xa5, 0x98),
            selection: Rgb::new(0xfa, 0xbd, 0x2f),
            selection_bg: Rgb::new(0x50, 0x49, 0x45),
            border: Rgb::new(0x50, 0x49, 0x45),
            root: Rgb::new(0xfa, 0xbd, 0x2f),
            connection: Rgb::new(0x83, 0xa5, 0x98),
            success: Rgb::new(0xb8, 0xbb, 0x26),
            warning: Rgb::new(0xfa, 0xbd, 0x2f),
            danger: Rgb::new(0xfb, 0x49, 0x34),
            palette: vec![
                Rgb::new(0x83, 0xa5, 0x98),
                Rgb::new(0xb8, 0xbb, 0x26),
                Rgb::new(0xfe, 0x80, 0x19),
                Rgb::new(0xd3, 0x86, 0x9b),
                Rgb::new(0x8e, 0xc0, 0x7c),
                Rgb::new(0xfb, 0x49, 0x34),
                Rgb::new(0xfa, 0xbd, 0x2f),
                Rgb::new(0xd5, 0xc4, 0xa1),
            ],
        }
    }

    fn dark() -> Theme {
        Theme {
            name: "Dark".into(),
            dark: true,
            terminal: false,
            background: Rgb::new(0x0f, 0x17, 0x2a),
            surface: Rgb::new(0x1e, 0x29, 0x3b),
            surface_alt: Rgb::new(0x33, 0x41, 0x55),
            foreground: Rgb::new(0xe2, 0xe8, 0xf0),
            muted: Rgb::new(0x94, 0xa3, 0xb8),
            accent: Rgb::new(0x38, 0xbd, 0xf8),
            selection: Rgb::new(0xfb, 0xbf, 0x24),
            selection_bg: Rgb::new(0x33, 0x41, 0x55),
            border: Rgb::new(0x47, 0x55, 0x69),
            root: Rgb::new(0xfb, 0xbf, 0x24),
            connection: Rgb::new(0x38, 0xbd, 0xf8),
            success: Rgb::new(0x4a, 0xde, 0x80),
            warning: Rgb::new(0xfb, 0xbf, 0x24),
            danger: Rgb::new(0xf8, 0x71, 0x71),
            palette: vec![
                Rgb::new(0x38, 0xbd, 0xf8),
                Rgb::new(0x4a, 0xde, 0x80),
                Rgb::new(0xfb, 0x92, 0x3c),
                Rgb::new(0xc0, 0x84, 0xfc),
                Rgb::new(0x22, 0xd3, 0xee),
                Rgb::new(0xf8, 0x71, 0x71),
                Rgb::new(0xfa, 0xcc, 0x15),
                Rgb::new(0xf4, 0x72, 0xb6),
            ],
        }
    }

    fn light() -> Theme {
        Theme {
            name: "Light".into(),
            dark: false,
            terminal: false,
            background: Rgb::new(0xf8, 0xfa, 0xfc),
            surface: Rgb::new(0xff, 0xff, 0xff),
            surface_alt: Rgb::new(0xf1, 0xf5, 0xf9),
            foreground: Rgb::new(0x0f, 0x17, 0x2a),
            muted: Rgb::new(0x64, 0x74, 0x8b),
            accent: Rgb::new(0x25, 0x63, 0xeb),
            selection: Rgb::new(0xd9, 0x77, 0x06),
            selection_bg: Rgb::new(0xdb, 0xea, 0xfe),
            border: Rgb::new(0xcb, 0xd5, 0xe1),
            root: Rgb::new(0x7c, 0x3a, 0xed),
            connection: Rgb::new(0x25, 0x63, 0xeb),
            success: Rgb::new(0x15, 0x80, 0x3d),
            warning: Rgb::new(0xb4, 0x53, 0x09),
            danger: Rgb::new(0xb9, 0x1c, 0x1c),
            palette: vec![
                Rgb::new(0x25, 0x63, 0xeb),
                Rgb::new(0x15, 0x80, 0x3d),
                Rgb::new(0xc2, 0x41, 0x0c),
                Rgb::new(0x7c, 0x3a, 0xed),
                Rgb::new(0x0e, 0x74, 0x90),
                Rgb::new(0xb9, 0x1c, 0x1c),
                Rgb::new(0xa1, 0x62, 0x07),
                Rgb::new(0xdb, 0x27, 0x77),
            ],
        }
    }

    fn terminal() -> Theme {
        Theme {
            name: "Terminal".into(),
            dark: true,
            terminal: true,
            background: Rgb::new(0, 0, 0),
            surface: Rgb::new(0, 0, 0),
            surface_alt: Rgb::new(0x33, 0x33, 0x33),
            foreground: Rgb::new(0xe5, 0xe5, 0xe5),
            muted: Rgb::new(0x80, 0x80, 0x80),
            accent: Rgb::new(0x5f, 0xaf, 0xff),
            selection: Rgb::new(0xff, 0xd7, 0x5f),
            selection_bg: Rgb::new(0x40, 0x40, 0x40),
            border: Rgb::new(0x66, 0x66, 0x66),
            root: Rgb::new(0xff, 0xd7, 0x5f),
            connection: Rgb::new(0x5f, 0xaf, 0xff),
            success: Rgb::new(0x5f, 0xd7, 0x5f),
            warning: Rgb::new(0xff, 0xaf, 0x5f),
            danger: Rgb::new(0xff, 0x5f, 0x5f),
            palette: vec![
                Rgb::new(0x5f, 0xaf, 0xff),
                Rgb::new(0x5f, 0xd7, 0x5f),
                Rgb::new(0xff, 0xaf, 0x5f),
                Rgb::new(0xd7, 0x87, 0xff),
                Rgb::new(0x5f, 0xd7, 0xd7),
                Rgb::new(0xff, 0x5f, 0x5f),
                Rgb::new(0xff, 0xd7, 0x5f),
                Rgb::new(0xd7, 0xaf, 0xff),
            ],
        }
    }

    /// Color for the given node color, or `fallback` for inherited/default.
    pub fn color_or(&self, color: Option<NodeColor>, fallback: Rgb) -> Rgb {
        color.map(NodeColor::rgb).unwrap_or(fallback)
    }
}

/// Precomputed terminal styles for a theme and capability.
#[derive(Debug, Clone, PartialEq)]
pub struct UiTheme {
    pub capability: ColorCapability,
    pub dark: bool,
    pub terminal: bool,
    pub background: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub foreground: Color,
    pub muted: Color,
    pub accent: Color,
    pub selection: Color,
    pub selection_bg: Color,
    pub on_selection: Color,
    pub border: Color,
    pub root: Color,
    pub connection: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub palette: Vec<Color>,
    pub rgb: Theme,
}

impl UiTheme {
    pub fn new(theme: Theme, capability: ColorCapability) -> Self {
        let bg = if theme.terminal {
            Color::Reset
        } else {
            to_tui(theme.background, capability)
        };
        let fg = if theme.terminal {
            Color::Reset
        } else {
            to_tui(theme.foreground, capability)
        };
        let surface = if theme.terminal {
            Color::Reset
        } else {
            to_tui(theme.surface, capability)
        };
        let on_selection = if theme.selection_bg.luminance() > 150 {
            to_tui(theme.foreground, capability)
        } else {
            to_tui(Rgb::new(0xff, 0xff, 0xff), capability)
        };
        Self {
            capability,
            dark: theme.dark,
            terminal: theme.terminal,
            background: bg,
            surface,
            surface_alt: to_tui(theme.surface_alt, capability),
            foreground: fg,
            muted: to_tui(theme.muted, capability),
            accent: to_tui(theme.accent, capability),
            selection: to_tui(theme.selection, capability),
            selection_bg: to_tui(theme.selection_bg, capability),
            on_selection,
            border: to_tui(theme.border, capability),
            root: to_tui(theme.root, capability),
            connection: to_tui(theme.connection, capability),
            success: to_tui(theme.success, capability),
            warning: to_tui(theme.warning, capability),
            danger: to_tui(theme.danger, capability),
            palette: theme
                .palette
                .iter()
                .map(|color| to_tui(*color, capability))
                .collect(),
            rgb: theme,
        }
    }

    /// Reserved focus ink bypasses all configurable node and palette colors.
    pub fn focus_colors(&self) -> (Color, Color) {
        let light = !self.dark;
        let black = self.rgb(Rgb::new(0, 0, 0));
        let white = self.rgb(Rgb::new(255, 255, 255));
        if light {
            (black, white)
        } else {
            (white, black)
        }
    }

    pub fn node_color(&self, color: NodeColor) -> Color {
        to_tui(color.rgb(), self.capability)
    }

    pub fn rgb(&self, color: Rgb) -> Color {
        to_tui(color, self.capability)
    }

    pub fn branch_color(&self, index: usize) -> Color {
        if self.palette.is_empty() {
            self.accent
        } else {
            self.palette[index % self.palette.len()]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_resolves() {
        for name in Theme::all_names() {
            let (theme, warnings) = Theme::resolve(name, None);
            assert!(warnings.is_empty(), "{name}: {warnings:?}");
            assert!(!theme.palette.is_empty());
        }
    }

    #[test]
    fn unknown_theme_warns_and_falls_back() {
        let (theme, warnings) = Theme::resolve("nope", None);
        assert_eq!(theme.name, "Catppuccin");
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn custom_overrides_merge_with_base() {
        let custom = CustomThemeConfig {
            base: Some("nord".into()),
            background: Some("#010203".into()),
            palette: vec!["#ff0000".into(), "#00ff00".into()],
            ..CustomThemeConfig::default()
        };
        let (theme, warnings) = Theme::resolve("custom", Some(&custom));
        assert!(warnings.is_empty());
        assert_eq!(theme.background, Rgb::new(1, 2, 3));
        assert_eq!(theme.palette[0], Rgb::new(255, 0, 0));
        assert!(theme.palette.len() >= 4);
    }

    #[test]
    fn bad_custom_colors_are_reported() {
        let custom = CustomThemeConfig {
            background: Some("not-a-color".into()),
            ..CustomThemeConfig::default()
        };
        let (_, warnings) = Theme::resolve("custom", Some(&custom));
        assert!(warnings.iter().any(|w| w.contains("background")));
    }

    #[test]
    fn rgb_converts_to_ansi256() {
        assert_eq!(rgb_to_ansi256(Rgb::new(255, 0, 0)), 196);
        assert!(rgb_to_ansi256(Rgb::new(128, 128, 128)) >= 232);
    }

    #[test]
    fn ansi16_maps_to_named_colors() {
        assert_eq!(ansi16_color(Rgb::new(250, 0, 0)), Color::LightRed);
    }

    #[test]
    fn terminal_theme_uses_reset_background() {
        let (theme, _) = Theme::resolve("terminal", None);
        let ui = UiTheme::new(theme, ColorCapability::TrueColor);
        assert_eq!(ui.background, Color::Reset);
    }

    #[test]
    fn selection_contrast_is_computed() {
        let (theme, _) = Theme::resolve("light", None);
        let ui = UiTheme::new(theme, ColorCapability::TrueColor);
        assert_eq!(ui.on_selection, Color::Rgb(0x0f, 0x17, 0x2a));
    }
}
