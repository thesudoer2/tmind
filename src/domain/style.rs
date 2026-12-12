//! Colors and node styling.

use serde::{Deserialize, Serialize};
use std::fmt;

/// An sRGB color used for SVG output and converted for terminal capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn parse_hex(value: &str) -> Option<Self> {
        let value = value.trim().trim_start_matches('#');
        if value.len() != 6 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let r = u8::from_str_radix(&value[0..2], 16).ok()?;
        let g = u8::from_str_radix(&value[2..4], 16).ok()?;
        let b = u8::from_str_radix(&value[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    /// Perceived luminance in the range 0..=255.
    pub fn luminance(self) -> u8 {
        ((u32::from(self.r) * 299 + u32::from(self.g) * 587 + u32::from(self.b) * 114) / 1000) as u8
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

/// Built-in named palette used by the color picker and TOML configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedColor {
    Red,
    Green,
    Blue,
    Yellow,
    Cyan,
    Magenta,
    Orange,
    Purple,
    White,
    Gray,
    Black,
}

impl NamedColor {
    pub const ALL: [NamedColor; 11] = [
        NamedColor::Red,
        NamedColor::Green,
        NamedColor::Blue,
        NamedColor::Yellow,
        NamedColor::Cyan,
        NamedColor::Magenta,
        NamedColor::Orange,
        NamedColor::Purple,
        NamedColor::White,
        NamedColor::Gray,
        NamedColor::Black,
    ];

    pub fn rgb(self) -> Rgb {
        match self {
            NamedColor::Red => Rgb::new(0xef, 0x44, 0x44),
            NamedColor::Green => Rgb::new(0x22, 0xc5, 0x5e),
            NamedColor::Blue => Rgb::new(0x3b, 0x82, 0xf6),
            NamedColor::Yellow => Rgb::new(0xea, 0xb3, 0x08),
            NamedColor::Cyan => Rgb::new(0x06, 0xb6, 0xd4),
            NamedColor::Magenta => Rgb::new(0xd9, 0x46, 0xef),
            NamedColor::Orange => Rgb::new(0xf9, 0x73, 0x16),
            NamedColor::Purple => Rgb::new(0xa8, 0x55, 0xf7),
            NamedColor::White => Rgb::new(0xf8, 0xfa, 0xfc),
            NamedColor::Gray => Rgb::new(0x94, 0xa3, 0xb8),
            NamedColor::Black => Rgb::new(0x1e, 0x29, 0x3b),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            NamedColor::Red => "Red",
            NamedColor::Green => "Green",
            NamedColor::Blue => "Blue",
            NamedColor::Yellow => "Yellow",
            NamedColor::Cyan => "Cyan",
            NamedColor::Magenta => "Magenta",
            NamedColor::Orange => "Orange",
            NamedColor::Purple => "Purple",
            NamedColor::White => "White",
            NamedColor::Gray => "Gray",
            NamedColor::Black => "Black",
        }
    }
}

/// A node color: one of the named palette entries or a custom RGB value.
///
/// Serialized as a string (`"blue"`) or an RGB object, keeping map files
/// human-readable and backwards compatible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NodeColor {
    Named(NamedColor),
    Rgb { r: u8, g: u8, b: u8 },
}

impl NodeColor {
    pub fn named(color: NamedColor) -> Self {
        NodeColor::Named(color)
    }

    pub fn rgb(self) -> Rgb {
        match self {
            NodeColor::Named(color) => color.rgb(),
            NodeColor::Rgb { r, g, b } => Rgb::new(r, g, b),
        }
    }

    /// Prefer a named color when the RGB value matches one exactly. This keeps
    /// round-tripped files readable while remaining lossless.
    pub fn from_rgb(rgb: Rgb) -> Self {
        for color in NamedColor::ALL {
            if color.rgb() == rgb {
                return NodeColor::Named(color);
            }
        }
        NodeColor::Rgb {
            r: rgb.r,
            g: rgb.g,
            b: rgb.b,
        }
    }

    pub fn label(self) -> String {
        match self {
            NodeColor::Named(color) => color.label().to_string(),
            NodeColor::Rgb { r, g, b } => format!("#{r:02x}{g:02x}{b:02x}"),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let lower = value.trim().to_ascii_lowercase();
        for color in NamedColor::ALL {
            if lower == color.label().to_ascii_lowercase()
                || lower == format!("{color:?}").to_ascii_lowercase()
            {
                return Some(NodeColor::Named(color));
            }
        }
        Rgb::parse_hex(&lower).map(NodeColor::from_rgb)
    }
}

impl fmt::Display for NodeColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label())
    }
}

/// Automatic color sequence for first-level branches.
pub const BRANCH_PALETTE: [NamedColor; 8] = [
    NamedColor::Blue,
    NamedColor::Green,
    NamedColor::Orange,
    NamedColor::Purple,
    NamedColor::Cyan,
    NamedColor::Red,
    NamedColor::Yellow,
    NamedColor::Magenta,
];

/// Presentation attributes for a node. `None` means "inherit / use theme".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<NodeColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<NodeColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<NodeColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<NodeColor>,
    #[serde(default = "default_true")]
    pub inherit_color: bool,
}

fn default_true() -> bool {
    true
}

impl Default for NodeStyle {
    fn default() -> Self {
        Self {
            foreground: None,
            background: None,
            border: None,
            connection: None,
            inherit_color: true,
        }
    }
}

impl NodeStyle {
    pub fn is_default(&self) -> bool {
        self.foreground.is_none()
            && self.background.is_none()
            && self.border.is_none()
            && self.connection.is_none()
            && self.inherit_color
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_serialize_readably() {
        let named = NodeColor::Named(NamedColor::Cyan);
        assert_eq!(serde_json::to_string(&named).unwrap(), "\"cyan\"");
        let rgb = NodeColor::Rgb { r: 1, g: 2, b: 255 };
        let encoded = serde_json::to_string(&rgb).unwrap();
        let decoded: NodeColor = serde_json::from_str(&encoded).unwrap();
        assert_eq!(rgb, decoded);
    }

    #[test]
    fn parses_hex_and_names() {
        assert_eq!(
            NodeColor::parse("#ff0000"),
            Some(NodeColor::Rgb { r: 255, g: 0, b: 0 })
        );
        assert_eq!(
            NodeColor::parse("orange"),
            Some(NodeColor::Named(NamedColor::Orange))
        );
        assert!(NodeColor::parse("not-a-color").is_none());
    }

    #[test]
    fn style_defaults_to_inheriting() {
        let style = NodeStyle::default();
        assert!(style.inherit_color);
        assert!(style.is_default());
    }
}
