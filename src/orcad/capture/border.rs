//! The border of a page with its zones.

use ecad_model::geometry::{Fill, HAlign, Point, Shape, Size, Stroke, Text, VAlign};
use ecad_model::schematic::{SchGraphic, Sheet, unit_letters};

/// Text height of the zone names, nanometres.
pub(super) const ZONE_TEXT: i64 = 1_270_000;
/// Most zones along a side of a page.
const MAX_ZONES: u16 = 100;

/// Draws the two lines of a border, with numbers across and letters down that count from the lower right corner.
pub(super) fn draw(sheet: &mut Sheet, paper: Size, strip: i64, zones: [u16; 2]) {
    let line = |start: Point, end: Point| SchGraphic {
        shape: Shape::Line { start, end },
        stroke: Stroke::default(),
        fill: Fill::None,
    };
    for inset in [0, strip] {
        let shape = Shape::Rect {
            min: Point::new(inset, inset),
            max: Point::new(paper.width - inset, paper.height - inset),
            corner_radius: 0,
        };
        sheet.graphics.push(SchGraphic {
            shape,
            stroke: Stroke::default(),
            fill: Fill::None,
        });
    }
    if strip == 0 {
        return;
    }
    let mut name = |text: String, at: Point| {
        let mut text = Text::new(text, at);
        text.style.h_align = HAlign::Center;
        text.style.v_align = VAlign::Middle;
        text.style.height = ZONE_TEXT.min(strip * 3 / 4);
        sheet.texts.push(text);
    };
    let [columns, rows] = zones.map(|z| i64::from(z.min(MAX_ZONES)));
    for index in 0..columns {
        let middle = paper.width * (2 * index + 1) / (2 * columns);
        for y in [strip / 2, paper.height - strip / 2] {
            name((columns - index).to_string(), Point::new(middle, y));
        }
    }
    for index in 0..rows {
        let middle = paper.height * (2 * index + 1) / (2 * rows);
        let letter = unit_letters(u32::try_from(index + 1).unwrap_or(1));
        for x in [strip / 2, paper.width - strip / 2] {
            name(letter.clone(), Point::new(x, middle));
        }
    }
    for index in 1..columns {
        let x = paper.width * index / columns;
        for (from, to) in [(0, strip), (paper.height - strip, paper.height)] {
            sheet
                .graphics
                .push(line(Point::new(x, from), Point::new(x, to)));
        }
    }
    for index in 1..rows {
        let y = paper.height * index / rows;
        for (from, to) in [(0, strip), (paper.width - strip, paper.width)] {
            sheet
                .graphics
                .push(line(Point::new(from, y), Point::new(to, y)));
        }
    }
}
