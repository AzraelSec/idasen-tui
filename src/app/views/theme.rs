use super::{ACCENT, MINT, MUTED};
use ratatui::{
    buffer::Buffer,
    style::Color::{self, *},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::app) enum Theme {
    #[default]
    Nordic,
    Light,
    Terminal,
}

impl Theme {
    pub(in crate::app) fn from_env() -> Self {
        match std::env::var("IDASEN_THEME").as_deref() {
            Ok("light") => Self::Light,
            Ok("terminal") => Self::Terminal,
            _ => Self::Nordic,
        }
    }

    pub(in crate::app) fn next(self) -> Self {
        match self {
            Self::Nordic => Self::Light,
            Self::Light => Self::Terminal,
            Self::Terminal => Self::Nordic,
        }
    }

    pub(super) fn surface(self, focused: bool) -> Color {
        match (self, focused) {
            (Self::Nordic, true) => Rgb(26, 48, 61),
            (Self::Nordic, false) => Rgb(24, 35, 47),
            (Self::Light, true) => Rgb(225, 243, 250),
            (Self::Light, false) => Rgb(255, 255, 255),
            (Self::Terminal, _) => Reset,
        }
    }

    // Translate the common widget colors after overlays have cleared their cells.
    pub(super) fn apply(self, buffer: &mut Buffer) {
        let [bg, text, accent, muted, ok, warning, error]: [Color; 7] = match self {
            Self::Nordic => [
                Rgb(17, 24, 32),
                Rgb(235, 242, 246),
                ACCENT,
                MUTED,
                MINT,
                Rgb(255, 202, 118),
                Rgb(255, 135, 135),
            ],
            Self::Light => [
                Rgb(248, 250, 252),
                Rgb(25, 36, 49),
                Rgb(0, 93, 125),
                Rgb(73, 89, 109),
                Rgb(0, 101, 70),
                Rgb(143, 72, 0),
                Rgb(175, 27, 42),
            ],
            Self::Terminal => [Reset, Reset, Cyan, Reset, Green, Yellow, Red],
        };
        for cell in &mut buffer.content {
            if cell.bg == ACCENT {
                cell.bg = accent;
            } else if cell.bg == Reset {
                cell.bg = bg;
            }
            cell.fg = match cell.fg {
                ACCENT => accent,
                MUTED => muted,
                MINT | Green => ok,
                Yellow => warning,
                LightRed => error,
                _ if cell.modifier.contains(ratatui::style::Modifier::REVERSED) => accent,
                _ => text,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;
    #[test]
    fn cycles_palettes_and_respects_terminal_defaults() {
        let mut b = Buffer::empty(Rect::new(0, 0, 2, 1));
        for theme in [Theme::Nordic, Theme::Light, Theme::Terminal] {
            b.reset();
            b.content[0].fg = ACCENT;
            theme.apply(&mut b);
            assert_ne!(b.content[0].fg, b.content[1].fg);
            if theme == Theme::Terminal {
                assert_eq!(b.content[1].bg, Reset);
            } else {
                assert_ne!(b.content[1].fg, b.content[1].bg);
            }
        }
        assert_eq!(Theme::Nordic.next().next().next(), Theme::Nordic);
    }
}
