//! Poured copper: what the user drew and what the program filled.

use ecad_model::geometry::{Contour, PathSegment};
use ecad_model::{Coord, Point};

use super::lines::{Lines, Unit, count, integer, number, words};
use super::shapes::circle_of;
use crate::notes::Notes;
use crate::pads::layout::model::{Path, Pour, PourKind, PourPiece};

/// Reads the section with the poured areas.
pub(super) fn pours(lines: &mut Lines<'_>, unit: Unit, notes: &mut Notes) -> Vec<Pour> {
    let mut pours = Vec::new();
    while let Some(line) = lines.take() {
        let head = words(line);
        let kind = match head.get(1).copied() {
            Some("POUROUT") => PourKind::Outline,
            Some("HATOUT") => PourKind::Fill,
            Some("VOIDOUT") => PourKind::Void,
            Some("PADTHERM" | "VIATHERM") => PourKind::Thermal,
            _ => {
                if !line.trim_start().starts_with(".REUSE.") {
                    notes.add(super::skipped(), line.trim());
                }
                continue;
            }
        };
        let origin = unit.point(head.get(2..).unwrap_or_default());
        let origin = origin.unwrap_or_default();
        // The circuit that it is reused from is not in the model.
        let _ = lines.take_if(|l| l.trim_start().starts_with(".REUSE."));
        let mut pieces = Vec::new();
        for _ in 0..count(head.get(4)) {
            let Some(piece) = piece(lines, unit, origin) else {
                break;
            };
            pieces.push(piece);
        }
        let word = |at: usize| head.get(at).map(|w| (*w).to_owned());
        pours.push(Pour {
            name: word(0).unwrap_or_default(),
            kind,
            owner: word(6),
            // The names after the owner of a thermal relief are indices.
            net: word(7).filter(|net| kind != PourKind::Thermal && net != "-1"),
            grid: unit.read(head.get(8)).max(0),
            priority: integer(head.get(10)),
            pieces,
        });
    }
    pours
}

/// `type corners arcs width level`, then the corners.
fn piece(lines: &mut Lines<'_>, unit: Unit, origin: Point) -> Option<PourPiece> {
    let is_piece = |line: &str| {
        let word = line.split_whitespace().next();
        matches!(
            word,
            Some("POLY" | "SEG" | "CIRCLE" | "CUTOUT" | "CIRCUT" | "POCUT")
        )
    };
    let head = words(lines.take_if(is_piece)?);
    let mut rows = Vec::new();
    let total = count(head.get(1)).saturating_add(count(head.get(2)));
    while rows.len() < total {
        let Some(row) = lines.numbers() else { break };
        rows.push(row);
    }
    let word = *head.first()?;
    let contour = match word {
        "CIRCLE" | "CIRCUT" => circle_of(&rows, unit),
        _ => Some(outline(&rows, unit)),
    };
    let mut contour = contour.unwrap_or_default();
    contour.translate(origin);
    let path = Path {
        contour,
        closed: word != "SEG",
    };
    let width: Coord = unit.read(head.get(3)).max(0);
    Some(PourPiece {
        path,
        cut: matches!(word, "CUTOUT" | "CIRCUT" | "POCUT"),
        width,
        level: integer(head.get(4)).unwrap_or(0),
    })
}

/// A row with four numbers is the centre of an arc from the corner before it to the corner after it.
fn outline(rows: &[Vec<&str>], unit: Unit) -> Contour {
    let mut contour = Contour::default();
    let mut started = false;
    let mut arc = None;
    for row in rows {
        let Some(at) = unit.point(row) else { continue };
        if let Some(sweep) = number(row.get(3)) {
            arc = Some((at, (sweep / 10.0).clamp(-360.0, 360.0)));
        } else if started {
            contour.segments.push(match arc.take() {
                Some((center, sweep)) => PathSegment::Arc {
                    center,
                    to: at,
                    sweep,
                },
                None => PathSegment::Line { to: at },
            });
        } else {
            contour.start = at;
            started = true;
        }
    }
    if let Some((center, sweep)) = arc {
        let to = contour.start;
        contour
            .segments
            .push(PathSegment::Arc { center, to, sweep });
    }
    contour
}
