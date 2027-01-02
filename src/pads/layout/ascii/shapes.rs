//! Pieces, texts and labels, which drawings and decals write the same way.

use ecad_model::Point;
use ecad_model::geometry::{Contour, Dash, HAlign, PathSegment, VAlign};

use super::lines::{Lines, Unit, count, integer, length, number, words};
use crate::pads::layout::model::{Font, Label, Path, Piece, PieceKind, Restrictions, Text};

/// The order of the numbers after the width in the first line of a piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum Columns {
    /// The level, then what belongs to the kind of the piece.
    Level,
    /// The line style, then the level and the rest.
    StyleLevel,
    /// The level, then the line style or the keep-out as a number: decal libraries.
    LevelStyle,
}

/// How a file writes its pieces and texts, which depends on its version.
#[derive(Debug, Clone, Copy)]
pub(in super::super) struct Style {
    pub columns: Columns,
    /// Whether a line with the font comes before each text.
    pub fonts: bool,
}

/// What a piece keyword says: the kind, whether it is closed and whether it is a circle.
fn keyword(word: &str) -> Option<(PieceKind, bool, bool)> {
    Some(match word {
        "OPEN" | "ARWLN1" | "ARWLN2" | "EXTLN1" | "EXTLN2" => (PieceKind::Line, false, false),
        "CLOSED" | "ARWHD1" | "ARWHD2" => (PieceKind::Line, true, false),
        "CIRCLE" => (PieceKind::Line, true, true),
        "BRDCLS" | "BRDCUT" => (PieceKind::BoardCut, true, false),
        "BRDCIR" | "BRDCCO" => (PieceKind::BoardCut, true, true),
        "COPCLS" => (PieceKind::Copper, true, false),
        "COPCIR" => (PieceKind::Copper, true, true),
        "COPOPN" => (PieceKind::CopperLine, false, false),
        "COPCUT" => (PieceKind::CopperCut, true, false),
        "COPCCO" | "CIRCUR" => (PieceKind::CopperCut, true, true),
        "KPTCLS" => (PieceKind::Keepout, true, false),
        "KPTCIR" => (PieceKind::Keepout, true, true),
        _ => return None,
    })
}

/// Whether a line starts a piece.
fn is_piece(line: &str) -> bool {
    let first = line.split_whitespace().next();
    first.is_some_and(|w| keyword(w).is_some() || matches!(w, "TAG" | "BASPNT"))
}

/// Reads up to `total` pieces and moves them by `origin`.
pub(in super::super) fn pieces(
    lines: &mut Lines<'_>,
    total: usize,
    unit: Unit,
    origin: Point,
    style: Style,
) -> Vec<Piece> {
    let mut read = Vec::new();
    for _ in 0..total {
        let Some(line) = lines.take_if(is_piece) else {
            break;
        };
        let head = words(line);
        let corners = corners(lines, count(head.get(1)));
        read.extend(piece(&head, &corners, unit, origin, style.columns));
    }
    read
}

/// The number lines of a piece.
fn corners<'a>(lines: &mut Lines<'a>, total: usize) -> Vec<Vec<&'a str>> {
    let mut read = Vec::new();
    while read.len() < total {
        let Some(corner) = lines.numbers() else { break };
        read.push(corner);
    }
    read
}

fn piece(
    head: &[&str],
    corners: &[Vec<&str>],
    unit: Unit,
    origin: Point,
    columns: Columns,
) -> Option<Piece> {
    let styled = columns == Columns::StyleLevel && integer(head.get(4)).is_some();
    let level = integer(head.get(if styled { 4 } else { 3 })).unwrap_or(0);
    let rest = head.get(if styled { 5 } else { 4 }..).unwrap_or_default();
    let word = *head.first()?;
    let (kind, closed, circle) = match word {
        "TAG" if level == 1 => (PieceKind::GroupStart, false, false),
        "TAG" => (PieceKind::GroupEnd, false, false),
        _ => keyword(word)?,
    };
    let contour = if circle {
        circle_of(corners, unit)
    } else {
        outline(corners, unit)
    };
    let mut contour = contour.unwrap_or_default();
    contour.translate(origin);
    let dash = match columns {
        Columns::StyleLevel if styled => dash(integer(head.get(3)).unwrap_or(0)),
        Columns::LevelStyle => dash(integer(head.get(4)).map_or(0, |v| -1 - v)),
        Columns::StyleLevel | Columns::Level => Dash::Solid,
    };
    Some(Piece {
        kind,
        path: Path { contour, closed },
        width: unit.read(head.get(2)).max(0),
        level,
        dash,
        restrictions: restrictions(rest.first().copied().unwrap_or_default()),
        terminal: rest.first().and_then(|t| t.parse().ok()),
    })
}

fn dash(style: i32) -> Dash {
    match style {
        1 => Dash::Dash,
        2 => Dash::Dot,
        3 => Dash::DashDot,
        4 => Dash::DashDotDot,
        _ => Dash::Solid,
    }
}

/// The letters of a keep-out, or in a library its bits.
fn restrictions(word: &str) -> Restrictions {
    if let Ok(bits) = word.parse::<u32>() {
        return Restrictions {
            parts: bits & 1 != 0,
            height: false,
            tracks: bits & 2 != 0,
            pours: bits & 4 != 0,
            vias: bits & 8 != 0,
            other: bits & 0x70 != 0,
        };
    }
    Restrictions {
        parts: word.contains('P'),
        height: word.contains('H'),
        tracks: word.contains('R'),
        pours: word.contains('C'),
        vias: word.contains('V'),
        other: word.contains(['T', 'A']),
    }
}

/// A circle from the two ends of one diameter.
pub(super) fn circle_of(corners: &[Vec<&str>], unit: Unit) -> Option<Contour> {
    let a = unit.point(corners.first()?)?;
    let b = unit.point(corners.get(1)?)?;
    Some(Contour::circle(a.lerp(b, 0.5), length(a.distance(b) / 2.0)))
}

/// Lines and arcs through the corners. A corner with an arc has the angle where it begins, the sweep, both in tenths
/// of a degree, and the box around the whole circle.
fn outline(corners: &[Vec<&str>], unit: Unit) -> Option<Contour> {
    let start = unit.point(corners.first()?)?;
    let mut segments = Vec::with_capacity(corners.len());
    for pair in corners.windows(2) {
        let [from, to] = pair else { continue };
        let Some(to) = unit.point(to) else { continue };
        segments.push(match arc_of(from, unit) {
            Some((center, sweep)) => PathSegment::Arc { center, to, sweep },
            None => PathSegment::Line { to },
        });
    }
    Some(Contour { start, segments })
}

/// The centre and the sweep of the arc that begins at a corner.
fn arc_of(corner: &[&str], unit: Unit) -> Option<(Point, f64)> {
    let sweep = number(corner.get(3))? / 10.0;
    let low = unit.point(corner.get(4..)?)?;
    let high = unit.point(corner.get(6..)?)?;
    (sweep != 0.0).then(|| (low.lerp(high, 0.5), sweep.clamp(-360.0, 360.0)))
}

/// Reads a text: its place, its font where the version has one, and its content.
pub(in super::super) fn text(
    lines: &mut Lines<'_>,
    unit: Unit,
    origin: Point,
    style: Style,
) -> Option<Text> {
    let row = lines.row(6)?;
    let mut text = place(&row, unit)?;
    text.at = text.at + origin;
    finish_text(lines, &mut text, style);
    Some(text)
}

/// Reads a label: which part of the attribute is shown, then the same as a text.
pub(in super::super) fn label(lines: &mut Lines<'_>, unit: Unit, style: Style) -> Option<Label> {
    let (value, name) = shown(lines.peek()?)?;
    let line = lines.take()?;
    let row = words(line);
    let mut text = place(row.get(1..)?, unit)?;
    let upright = matches!(row.last(), Some(&("ORTHO" | "ANGLED")));
    finish_text(lines, &mut text, style);
    Some(Label {
        text,
        value,
        name,
        upright,
    })
}

/// Whether the value and the name of an attribute are shown.
fn shown(line: &str) -> Option<(bool, bool)> {
    Some(match line.split_whitespace().next()? {
        "VALUE" => (true, false),
        "NAME" | "FULL_NAME" => (false, true),
        "BOTH" | "FULL_BOTH" => (true, true),
        "NONE" => (false, false),
        _ => return None,
    })
}

/// The numbers and words of a text: `x y rotation level height pen [M|N] [horizontal] [vertical]`.
fn place(row: &[&str], unit: Unit) -> Option<Text> {
    let mut text = Text {
        at: unit.point(row)?,
        rotation: number(row.get(2)).unwrap_or(0.0),
        level: integer(row.get(3)).unwrap_or(0),
        height: unit.read(row.get(4)).max(0),
        pen: unit.read(row.get(5)).max(0),
        v_align: VAlign::Bottom,
        ..Text::default()
    };
    let mut horizontal = None;
    for word in row.iter().skip(6) {
        match *word {
            "M" => text.mirrored = true,
            "LEFT" => horizontal = Some(HAlign::Left),
            "RIGHT" => horizontal = Some(HAlign::Right),
            "CENTER" if horizontal.is_none() => horizontal = Some(HAlign::Center),
            "CENTER" => text.v_align = VAlign::Middle,
            "UP" => text.v_align = VAlign::Top,
            _ => {}
        }
    }
    text.h_align = horizontal.unwrap_or_default();
    Some(text)
}

fn finish_text(lines: &mut Lines<'_>, text: &mut Text, style: Style) {
    let mut breaks = false;
    let mut content = lines.content().unwrap_or_default();
    if style.fonts && is_font(content) {
        text.font = font(content);
        breaks = content.contains(",H=");
        content = lines.content().unwrap_or_default();
    }
    text.content = content.trim().replace("\\n", "\n");
    if breaks {
        // The web program that writes its fonts this way writes a line break as a low line.
        text.content = text.content.replace('_', "\n");
    }
}

/// Whether a line is the place of a text. A corner with an arc has more numbers.
pub(super) fn is_place(line: &str) -> bool {
    let mut row = line.split_whitespace();
    (0..6).all(|_| number(row.next().as_ref()).is_some()) && number(row.next().as_ref()).is_none()
}

/// A part, decal or jumper label has a display mode before the six numbers.
pub(super) fn is_label_place(line: &str) -> bool {
    shown(line).is_some()
        && line
            .trim_start()
            .split_once(char::is_whitespace)
            .is_some_and(|(_, row)| is_place(row))
}

pub(super) fn is_font(line: &str) -> bool {
    let first = line.trim_start().split([',', ':', ' ']).next();
    matches!(
        first,
        Some("Regular" | "Bold" | "Italic" | "Underline" | "Default")
    )
}

/// A font line: the styles, then the name of the face. A face in angle brackets is drawn with a pen.
pub(in super::super) fn font(line: &str) -> Font {
    let line = line.trim();
    let (styles, face) = line.split_once(' ').unwrap_or((line, ""));
    let face = face.trim();
    let drawn = face.is_empty() || face.starts_with('<') || styles == "Default";
    Font {
        face: (!drawn).then(|| face.to_owned()),
        bold: styles.contains("Bold"),
        italic: styles.contains("Italic"),
    }
}
