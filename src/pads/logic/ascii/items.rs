//! Texts and drawings, which look the same on a sheet and in a symbol.

use ecad_model::geometry::Point;

use super::super::data::{Arc, Corner, Drawing, Piece, PieceKind, TextItem, TextPlace, dash, mils};
use super::cursor::{Fields, Lines, font, starts_with_numbers, upright};

/// Most corners or records that are reserved for before they are read.
const RESERVE: usize = 1024;

/// `x y rotation justification height width [flag] [font]`. Gives the flag too.
pub(super) fn text_place(line: &str) -> (TextPlace, i64) {
    let mut fields = Fields::new(line);
    let at = fields.point();
    let place = TextPlace {
        at,
        upright: upright(fields.number()),
        justification: fields.integer() as u8,
        height: fields.length(),
        width: fields.length(),
        ..TextPlace::default()
    };
    let flag = if fields.is_number() {
        fields.integer()
    } else {
        0
    };
    let font = font(fields.rest());
    (TextPlace { font, ..place }, flag)
}

/// The place of a text and its content, on two lines.
fn text_item(lines: &mut Lines<'_>) -> Option<TextItem> {
    let (place, flag) = text_place(lines.next()?);
    Some(TextItem {
        place,
        text: lines.content()?.to_owned(),
        field: flag & 1 != 0,
    })
}

/// Texts for as long as there is one, at most `count`.
pub(super) fn text_items(lines: &mut Lines<'_>, count: usize) -> Vec<TextItem> {
    let mut texts = Vec::with_capacity(count.min(RESERVE));
    while texts.len() < count
        && lines
            .peek()
            .is_some_and(|line| starts_with_numbers(line, 4))
    {
        let Some(text) = text_item(lines) else {
            break;
        };
        texts.push(text);
    }
    texts
}

/// The free texts of a sheet.
pub(super) fn free_texts(lines: &mut Lines<'_>) -> Vec<TextItem> {
    let mut texts = Vec::new();
    while lines.peek().is_some() {
        let found = text_items(lines, usize::MAX);
        if found.is_empty() {
            lines.next();
        }
        texts.extend(found);
    }
    texts
}

/// The drawings of a sheet.
pub(super) fn drawings(lines: &mut Lines<'_>) -> Vec<Drawing> {
    let mut drawings = Vec::new();
    while let Some(line) = lines.next_filled() {
        let mut fields = Fields::new(line);
        let name = fields.word().to_owned();
        if !matches!(fields.word(), "LINES" | "BOARD" | "COPPER" | "KEEPOUT") {
            continue;
        }
        let at = fields.point();
        let (pieces, texts) = (fields.count(), fields.count());
        drawings.push(Drawing {
            name,
            at,
            pieces: self::pieces(lines, pieces),
            texts: text_items(lines, texts),
        });
    }
    drawings
}

/// `count` pieces, or fewer when something else comes.
pub(super) fn pieces(lines: &mut Lines<'_>, count: usize) -> Vec<Piece> {
    let mut pieces = Vec::with_capacity(count.min(RESERVE));
    while pieces.len() < count {
        while lines.next_if(|line| line.trim().is_empty()).is_some() {}
        let Some(kind) = lines.peek().and_then(piece_kind) else {
            break;
        };
        let mut fields = Fields::new(lines.next().unwrap_or_default());
        fields.word();
        let corners = fields.count();
        pieces.push(Piece {
            kind,
            width: fields.length(),
            dash: dash(line_style(&mut fields)),
            corners: self::corners(lines, corners),
        });
    }
    pieces
}

/// The style is the last number. A library puts the layer before it.
fn line_style(fields: &mut Fields<'_>) -> i64 {
    let first = fields.integer();
    if fields.is_number() {
        fields.integer()
    } else {
        first
    }
}

pub(super) fn piece_kind(line: &str) -> Option<PieceKind> {
    match line.split_whitespace().next()? {
        "OPEN" | "COPOPN" => Some(PieceKind::Open),
        "CLOSED" => Some(PieceKind::Closed),
        "CIRCLE" | "COPCIR" => Some(PieceKind::Circle),
        "COPCLS" => Some(PieceKind::Filled),
        _ => None,
    }
}

/// Corners `x y`, or `x y angle sweep x1 y1 x2 y2` where an arc starts.
fn corners(lines: &mut Lines<'_>, count: usize) -> Vec<Corner> {
    let mut corners = Vec::with_capacity(count.min(RESERVE));
    while corners.len() < count {
        let Some(line) = lines.next_if(|line| starts_with_numbers(line, 2)) else {
            break;
        };
        let mut fields = Fields::new(line);
        let at = fields.point();
        let arc = starts_with_numbers(line, 8).then(|| {
            fields.number();
            let clockwise = fields.number() < 0.0;
            let (a, b) = (fields.point(), fields.point());
            Arc {
                min: Point::new(a.x.min(b.x), a.y.min(b.y)),
                max: Point::new(a.x.max(b.x), a.y.max(b.y)),
                clockwise,
            }
        });
        corners.push(Corner { at, arc });
    }
    corners
}

/// Points for as long as there is one, at most `count`.
pub(super) fn points(lines: &mut Lines<'_>, count: usize) -> Vec<Point> {
    let mut points = Vec::with_capacity(count.min(RESERVE));
    while points.len() < count {
        let Some(line) = lines.next_if(|line| starts_with_numbers(line, 2)) else {
            break;
        };
        points.push(Fields::new(line).point());
    }
    points
}

/// A length in mils that a setting gives.
pub(super) fn setting(value: &str) -> i64 {
    mils(Fields::new(value).number())
}
