//! The terminal UI's colours. Screens are drawn in full colour on a background of their own, and
//! what's drawn is turned into what the terminal can show last of all.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style as Drawn},
};

use hark_core::show::style;

/// Colours by what they're for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub background: Color,
    /// Behind what's said above a view, and dialogs.
    pub raised: Color,
    /// The bars at the top and bottom.
    pub bar: Color,
    pub lines: Color,
    pub text: Color,
    pub dim: Color,
    /// What's chosen, and a dialog's border.
    pub accent: Color,
    pub cursor: Color,
    /// Titles, headings and the tab that's open.
    pub title: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
    pub blue: Color,
    pub magenta: Color,
    pub cyan: Color,
    /// The longest chain: a colour that can't be taken for red, which means trouble.
    pub chain: Color,
}

const fn rgb(n: u32) -> Color {
    let [_, r, g, b] = n.to_be_bytes();
    Color::Rgb(r, g, b)
}

pub const DARK: Theme = Theme {
    name: "dark",
    background: rgb(0x12_1416),
    raised: rgb(0x1c_1f23),
    bar: rgb(0x24_2f38),
    lines: rgb(0x2e_3b45),
    text: rgb(0xe0_e0e0),
    dim: rgb(0x8e_959c),
    accent: rgb(0xff_a62b),
    cursor: rgb(0x6b_4a1a),
    title: rgb(0x4a_a8f0),
    red: rgb(0xff_5c7a),
    green: rgb(0x7e_cb5f),
    yellow: rgb(0xff_a62b),
    blue: rgb(0xa8_85ff),
    magenta: rgb(0xe5_7ad0),
    cyan: rgb(0x58_d1eb),
    chain: rgb(0xb4_8ead),
};

pub const LIGHT: Theme = Theme {
    name: "light",
    background: rgb(0xfb_fbfa),
    raised: rgb(0xee_f0f2),
    bar: rgb(0xd8_e2ea),
    lines: rgb(0xc2_ccd4),
    text: rgb(0x1f_2328),
    dim: rgb(0x68_7078),
    accent: rgb(0xb3_5f00),
    cursor: rgb(0xff_dca8),
    title: rgb(0x00_5ea8),
    red: rgb(0xc0_1846),
    green: rgb(0x2a_7a1c),
    yellow: rgb(0xa3_5800),
    blue: rgb(0x6a_3fd0),
    magenta: rgb(0xa8_2c90),
    cyan: rgb(0x00_7690),
    chain: rgb(0x8a_4f86),
};

impl Theme {
    /// The one to begin with: light where the terminal says that its background is.
    pub fn of_terminal(colorfgbg: Option<&str>) -> Theme {
        let background = colorfgbg
            .and_then(|c| c.rsplit(';').next())
            .and_then(|b| b.parse::<u8>().ok());
        if matches!(background, Some(7 | 9..=15)) {
            LIGHT
        } else {
            DARK
        }
    }

    pub fn other(&self) -> Theme {
        if *self == DARK { LIGHT } else { DARK }
    }

    pub fn plain(&self) -> Drawn {
        Drawn::new().fg(self.text).bg(self.background)
    }

    pub fn lined(&self) -> Drawn {
        Drawn::new().fg(self.lines)
    }

    pub fn faint(&self) -> Drawn {
        Drawn::new().fg(self.dim)
    }

    pub fn bold(&self) -> Drawn {
        Drawn::new().add_modifier(Modifier::BOLD)
    }

    pub fn strong(&self, color: Color) -> Drawn {
        Drawn::new().fg(color).add_modifier(Modifier::BOLD)
    }

    /// What leads somewhere: nothing else is underlined.
    pub fn link(&self) -> Drawn {
        Drawn::new().fg(self.title).add_modifier(Modifier::UNDERLINED)
    }

    /// How text that the command line shows too is drawn here.
    pub fn drawn(&self, style: style::Style) -> Drawn {
        let mut out = Drawn::new();
        if let Some(color) = style.color {
            out = out.fg(match color {
                style::Color::Red => self.red,
                style::Color::Green => self.green,
                style::Color::Yellow => self.yellow,
                style::Color::Blue => self.blue,
                style::Color::Magenta => self.magenta,
                style::Color::Cyan => self.cyan,
            });
        } else if style.dim {
            out = out.fg(self.dim);
        }
        if style.bold {
            out = out.add_modifier(Modifier::BOLD);
        }
        if style.strike {
            out = out.add_modifier(Modifier::CROSSED_OUT);
        }
        if style.link {
            out = out.patch(self.link());
        }
        out
    }
}

/// How many colours the terminal shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Full,
    /// The 256 that nearly every terminal has.
    Indexed,
    /// None, as `NO_COLOR` asks: bold, underlined and reversed say it instead.
    None,
}

impl Depth {
    pub fn of_terminal(variable: impl Fn(&str) -> Option<String>) -> Depth {
        let given = |name| variable(name).filter(|v| !v.is_empty());
        if given("NO_COLOR").is_some() {
            return Depth::None;
        }
        match given("COLORTERM").as_deref() {
            Some("truecolor" | "24bit") => Depth::Full,
            _ => Depth::Indexed,
        }
    }

    /// Turn what was drawn in full colour into what there is.
    pub fn show(self, buffer: &mut Buffer, theme: &Theme) {
        match self {
            Depth::Full => {}
            Depth::Indexed => buffer.content.iter_mut().for_each(|cell| {
                (cell.fg, cell.bg) = (indexed(cell.fg), indexed(cell.bg));
            }),
            Depth::None => buffer.content.iter_mut().for_each(|cell| {
                if cell.bg == theme.cursor || cell.bg == theme.accent {
                    cell.modifier.insert(Modifier::REVERSED);
                }
                (cell.fg, cell.bg) = (Color::Reset, Color::Reset);
            }),
        }
    }
}

/// The nearest of the 256: in the cube of 6 by 6 by 6, or among the greys.
fn indexed(color: Color) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    const STEPS: [i32; 6] = [0, 95, 135, 175, 215, 255];
    let nearest = |v: u8| {
        (0_u8..)
            .zip(STEPS)
            .min_by_key(|(_, s)| (s - i32::from(v)).abs())
            .unwrap_or_default()
    };
    let far = |(x, y, z): (i32, i32, i32)| {
        let d = |a: i32, b: u8| (a - i32::from(b)).pow(2);
        d(x, r) + d(y, g) + d(z, b)
    };
    let ((ri, rs), (gi, gs), (bi, bs)) = (nearest(r), nearest(g), nearest(b));
    let average = (u16::from(r) + u16::from(g) + u16::from(b)) / 3;
    let grey = u8::try_from(average.saturating_sub(3) / 10).unwrap_or(23).min(23);
    let level = 8 + 10 * i32::from(grey);
    if far((level, level, level)) < far((rs, gs, bs)) {
        Color::Indexed(232 + grey)
    } else {
        Color::Indexed(16 + 36 * ri + 6 * gi + bi)
    }
}

/// Draw what's there fainter, for a dialog in front of it to stand out.
pub fn fade(buffer: &mut Buffer, area: Rect, theme: &Theme) {
    let Color::Rgb(r, g, b) = theme.background else {
        return;
    };
    let mix = |v: u8, to: u8| u8::try_from((u16::from(v) * 2 + u16::from(to) * 3) / 5).unwrap_or(to);
    let faded = |color: Color| match color {
        Color::Rgb(x, y, z) => Color::Rgb(mix(x, r), mix(y, g), mix(z, b)),
        other => other,
    };
    for place in area.intersection(buffer.area).positions() {
        if let Some(cell) = buffer.cell_mut(place) {
            (cell.fg, cell.bg) = (faded(cell.fg), faded(cell.bg));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_become_the_nearest_there_is() {
        for (color, index) in [
            (0xff_0000, 196),
            (0x00_0000, 16),
            (0xff_ffff, 231),
            (0x80_8080, 244),
            (0x12_1416, 233),
        ] {
            assert_eq!(indexed(rgb(color)), Color::Indexed(index), "{color:x}");
        }
        assert_eq!(indexed(Color::Reset), Color::Reset);
    }

    #[test]
    fn the_terminal_says_what_it_shows() {
        assert_eq!(Theme::of_terminal(Some("0;15")).name, "light");
        assert_eq!(Theme::of_terminal(Some("15;0")).name, "dark");
        assert_eq!(Theme::of_terminal(None).name, "dark");
        assert_eq!(
            Depth::of_terminal(|n| (n == "COLORTERM").then(|| "truecolor".into())),
            Depth::Full
        );
        assert_eq!(
            Depth::of_terminal(|n| (n == "NO_COLOR").then(|| "1".into())),
            Depth::None
        );
        assert_eq!(Depth::of_terminal(|_| None), Depth::Indexed);
    }
}
