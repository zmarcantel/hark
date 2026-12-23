//! A picture of the screen, as SVG: for a screenshot, and for looking at what the tests draw.

use std::fmt::Write;

use ratatui::{
    buffer::Buffer,
    style::{Color, Modifier},
};
use unicode_width::UnicodeWidthStr;

use super::theme::Theme;

const WIDE: f64 = 8.4;
const HIGH: usize = 18;

fn hex(color: Color, or: Color) -> String {
    match (color, or) {
        (Color::Rgb(r, g, b), _) | (_, Color::Rgb(r, g, b)) => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => "#808080".to_owned(),
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn picture(buffer: &Buffer, theme: &Theme) -> String {
    let area = buffer.area;
    let (wide, high) = (f64::from(area.width) * WIDE, usize::from(area.height) * HIGH);
    let (text_color, page) = theme.page();
    let back = hex(page, page);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {wide:.0} {high}\" font-family=\"Menlo, 'DejaVu Sans Mono', Consolas, \
         monospace\" font-size=\"14\">\n<rect width=\"100%\" height=\"100%\" fill=\"{back}\"/>\n"
    );
    let mut words = String::new();
    for row in 0..area.height {
        let top = usize::from(row) * HIGH;
        // Runs of cells that look the same, as one.
        let mut column = 0;
        while column < area.width {
            let Some(first) = buffer.cell((area.x + column, area.y + row)) else {
                break;
            };
            let look = first.style();
            let (mut text, mut many) = (String::new(), 0);
            while let Some(cell) = buffer
                .cell((area.x + column + many, area.y + row))
                .filter(|c| c.style() == look)
            {
                text.push_str(cell.symbol());
                // What follows a character two columns wide is an empty cell that belongs to it.
                many += u16::try_from(cell.symbol().width()).unwrap_or(1).max(1);
                if many > 1 && !cell.symbol().is_ascii() || column + many >= area.width {
                    break;
                }
            }
            let (mut front, mut behind) = (hex(first.fg, text_color), hex(first.bg, page));
            if first.modifier.contains(Modifier::REVERSED) {
                std::mem::swap(&mut front, &mut behind);
            }
            let (x, width) = (f64::from(column) * WIDE, f64::from(many) * WIDE);
            if behind != back {
                let _ = writeln!(
                    out,
                    "<rect x=\"{x:.1}\" y=\"{top}\" width=\"{width:.1}\" height=\"{HIGH}\" fill=\"{behind}\"/>"
                );
            }
            if !text.trim().is_empty() {
                let mut style = String::new();
                for (modifier, said) in [
                    (Modifier::BOLD, " font-weight=\"bold\""),
                    (Modifier::ITALIC, " font-style=\"italic\""),
                    (Modifier::UNDERLINED, " text-decoration=\"underline\""),
                    (Modifier::CROSSED_OUT, " text-decoration=\"line-through\""),
                ] {
                    if first.modifier.contains(modifier) {
                        style.push_str(said);
                    }
                }
                let _ = writeln!(
                    words,
                    "<text x=\"{x:.1}\" y=\"{}\" fill=\"{front}\"{style} textLength=\"{width:.1}\" xml:space=\"preserve\">{}</text>",
                    top + 14,
                    escaped(&text)
                );
            }
            column += many;
        }
    }
    out + &words + "</svg>\n"
}
