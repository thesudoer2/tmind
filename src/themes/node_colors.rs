//! Shared node colors for the editor, picker and diagram exports.

use super::{Theme, UiTheme};
use crate::domain::{MindMap, Node, NodeColor, Rgb};
use ratatui::style::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorPair {
    pub text: Rgb,
    pub fill: Rgb,
}

impl ColorPair {
    const fn new(text: Rgb, fill: Rgb) -> Self {
        Self { text, fill }
    }

    /// Keep a user-selected fill readable even when its ink is inherited.
    pub fn readable_text(self) -> Rgb {
        if self.text.luminance().abs_diff(self.fill.luminance()) >= 70 {
            self.text
        } else {
            contrasting_ink(self.fill)
        }
    }

    /// Connections run over the canvas, outside the node's colored fill.
    pub fn line_on(self, background: Rgb) -> Rgb {
        if self.text.luminance().abs_diff(background.luminance()) >= 60 {
            self.text
        } else if self.fill.luminance().abs_diff(background.luminance()) >= 60 {
            self.fill
        } else {
            contrasting_ink(background)
        }
    }
}

fn contrasting_ink(fill: Rgb) -> Rgb {
    if fill.luminance() < 128 {
        Rgb::new(255, 255, 255)
    } else {
        Rgb::new(0, 0, 0)
    }
}

impl UiTheme {
    pub fn node_pair(&self, pair: ColorPair) -> (Color, Color) {
        let fill = self.rgb(pair.fill);
        let text = self.rgb(pair.readable_text());
        // A 16-color terminal can quantize two distinct RGB values to one.
        let text = if text == fill {
            self.rgb(contrasting_ink(pair.fill))
        } else {
            text
        };
        (text, fill)
    }
}

// FreeMind foreground/background pairs from the sample map, including the
// neutral node styles and the root. The Light canvas stays light.
const LIGHT: [(&str, ColorPair); 7] = [
    (
        "Lavender",
        ColorPair::new(Rgb::new(0xd6, 0xc6, 0xff), Rgb::new(0x30, 0x25, 0x4d)),
    ),
    (
        "Mint",
        ColorPair::new(Rgb::new(0x8e, 0xed, 0xda), Rgb::new(0x10, 0x36, 0x32)),
    ),
    (
        "Peach",
        ColorPair::new(Rgb::new(0xff, 0xc2, 0x9b), Rgb::new(0x41, 0x29, 0x1e)),
    ),
    (
        "Sky",
        ColorPair::new(Rgb::new(0xa3, 0xd2, 0xff), Rgb::new(0x18, 0x29, 0x3a)),
    ),
    (
        "Silver",
        ColorPair::new(Rgb::new(0xe4, 0xea, 0xf4), Rgb::new(0x1c, 0x22, 0x30)),
    ),
    (
        "Slate",
        ColorPair::new(Rgb::new(0xcc, 0xd7, 0xe7), Rgb::new(0x24, 0x2f, 0x40)),
    ),
    (
        "Ice",
        ColorPair::new(Rgb::new(0xf8, 0xfa, 0xff), Rgb::new(0x2b, 0x39, 0x50)),
    ),
];

impl Theme {
    pub fn suggestions(&self) -> Vec<(String, ColorPair)> {
        if self.name == "Light" {
            return LIGHT
                .iter()
                .map(|(name, pair)| (name.to_string(), *pair))
                .collect();
        }
        self.palette
            .iter()
            .map(|&text| (text.hex(), self.pair_for(text)))
            .collect()
    }

    pub fn pair_for(&self, text: Rgb) -> ColorPair {
        if self.name == "Light" {
            if let Some((_, pair)) = LIGHT.iter().find(|(_, pair)| pair.text == text) {
                return *pair;
            }
        }
        // Tint the theme surface with the ink. For bright ink on light
        // surfaces, use a dark base to keep the text and fill distinct.
        let mut surface = if !self.dark && text.luminance() > 145 {
            Rgb::new(0x1c, 0x22, 0x30)
        } else {
            self.surface
        };
        if text.luminance().abs_diff(surface.luminance()) < 88 {
            surface = contrasting_ink(text);
        }
        let tint = |base: u8, ink: u8| ((u16::from(base) * 4 + u16::from(ink)) / 5) as u8;
        let fill = Rgb::new(
            tint(surface.r, text.r),
            tint(surface.g, text.g),
            tint(surface.b, text.b),
        );
        ColorPair::new(text, fill)
    }

    pub fn node_colors(&self, map: &MindMap, node: &Node) -> ColorPair {
        let text = map
            .effective_foreground(node.id)
            .map(NodeColor::rgb)
            .unwrap_or_else(|| {
                if node.id == map.root_id {
                    return self.root;
                }
                let branch = map.top_level_ancestor(node.id);
                let index = map.sibling_index(branch).unwrap_or(0);
                self.palette
                    .get(index % self.palette.len().max(1))
                    .copied()
                    .unwrap_or(self.accent)
            });
        let fill = node
            .style
            .background
            .map(NodeColor::rgb)
            .unwrap_or_else(|| self.pair_for(text).fill);
        ColorPair::new(text, fill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::ColorCapability;

    #[test]
    fn theme_suggestions_have_visible_fills_at_each_terminal_depth() {
        let mut map = MindMap::new("Colors");
        let child = map.add_child_direct(map.root_id, "Branch").unwrap();
        for name in Theme::all_names() {
            let theme = Theme::builtin(name).unwrap();
            let root = theme.node_colors(&map, map.root());
            let branch = theme.node_colors(&map, map.get(child).unwrap());
            assert_ne!(root.fill, theme.background);
            assert_ne!(branch.fill, theme.background);
            assert_ne!(root.fill, branch.fill);
            for mode in [
                ColorCapability::TrueColor,
                ColorCapability::Ansi256,
                ColorCapability::Ansi16,
            ] {
                let ui = UiTheme::new(theme.clone(), mode);
                for (_, pair) in theme.suggestions() {
                    let (ink, fill) = ui.node_pair(pair);
                    assert_ne!(ink, fill, "{name} {mode:?} {pair:?}");
                    assert_eq!(pair.text, pair.readable_text());
                }
            }
        }
    }

    #[test]
    fn explicit_fills_override_theme_tints_and_custom_palettes_supply_presets() {
        let custom = crate::config::CustomThemeConfig {
            palette: vec!["#ac9812".into(), "#047888".into()],
            ..Default::default()
        };
        let (theme, _) = Theme::resolve("custom", Some(&custom));
        assert_eq!(theme.suggestions()[0].1.text.hex(), "#ac9812");
        let mut map = MindMap::new("Explicit fill");
        map.root_mut().unwrap().style.background = NodeColor::parse("#30254d");
        assert_eq!(theme.node_colors(&map, map.root()).fill.hex(), "#30254d");
    }
}
