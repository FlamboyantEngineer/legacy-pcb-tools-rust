//! CAE decals and part types, in a schematic and in a library.

use super::super::data::{
    Decal, Gate, GatePin, Label, LabelSpot, PartKind, PartType, PinText, Terminal, Variant,
    special_kind,
};
use super::cursor::{Fields, Lines, font, starts_with_numbers, upright};
use super::items::{pieces, text_items, text_place};

/// All decals of a section.
pub(super) fn decals(lines: &mut Lines<'_>) -> Vec<Decal> {
    let mut decals = Vec::new();
    while let Some(line) = lines.next_filled() {
        if !starts_with_numbers(
            line.trim_start()
                .trim_start_matches(|c: char| !c.is_whitespace()),
            8,
        ) {
            continue;
        }
        decals.push(decal(line, lines));
    }
    decals
}

/// `name x y number_height number_width name_height name_width labels pieces texts terminals hidden [pin decal]`.
fn decal(line: &str, lines: &mut Lines<'_>) -> Decal {
    let mut fields = Fields::new(line);
    let name = fields.word().to_owned();
    fields.point();
    let [mut number_look, mut name_look] = [(); 2].map(|()| pin_text(&mut fields));
    let [labels, pieces, texts, terminals] = [(); 4].map(|()| fields.count());
    let hidden = fields.integer() as u32;
    lines.next_if(|line| line.starts_with("TIMESTAMP"));
    font_lines(lines, [&mut number_look, &mut name_look]);
    Decal {
        name,
        labels: decal_labels(lines, labels),
        pieces: self::pieces(lines, pieces),
        texts: text_items(lines, texts),
        terminals: self::terminals(lines, terminals),
        number_look,
        name_look,
        hidden,
    }
}

/// `height width`.
pub(super) fn pin_text(fields: &mut Fields<'_>) -> PinText {
    PinText {
        height: fields.length(),
        width: fields.length(),
        ..PinText::default()
    }
}

/// The fonts of the pin numbers and names, which files before version 2005 do not have.
pub(super) fn font_lines(lines: &mut Lines<'_>, looks: [&mut PinText; 2]) {
    for look in looks {
        let is_font = |line: &str| {
            !line.trim().is_empty() && !starts_with_numbers(line, 2) && !is_piece(line)
        };
        if let Some(line) = lines.next_if(is_font) {
            look.font = font(line);
        }
    }
}

fn is_piece(line: &str) -> bool {
    let first = line.split_whitespace().next();
    matches!(first, Some("OPEN" | "CLOSED" | "CIRCLE" | "COPCLS"))
}

/// Label places with the attribute names below them.
fn decal_labels(lines: &mut Lines<'_>, count: usize) -> Vec<Label> {
    let mut labels = Vec::new();
    while labels.len() < count {
        let Some(line) = lines.next_if(|line| starts_with_numbers(line, 6)) else {
            break;
        };
        labels.push(Label {
            place: text_place(line).0,
            name: lines.next().unwrap_or_default().trim().to_owned(),
            hidden: false,
        });
    }
    labels
}

/// Two lines for each terminal, the first with a `T` and the second with a `P`.
fn terminals(lines: &mut Lines<'_>, count: usize) -> Vec<Terminal> {
    let mut terminals = Vec::new();
    while terminals.len() < count {
        while lines.next_if(|line| line.trim().is_empty()).is_some() {}
        let is_terminal = |line: &str| {
            line.strip_prefix('T')
                .is_some_and(|rest| starts_with_numbers(rest, 4))
        };
        let Some(line) = lines.next_if(is_terminal) else {
            break;
        };
        let mut fields = Fields::new(line.trim_start_matches('T'));
        terminals.push(Terminal {
            at: fields.point(),
            turned: upright(fields.number()),
            mirror: fields.integer() as u8,
            number: label_spot(&mut fields),
            name: label_spot(&mut fields),
            pin_decal: fields.word().to_owned(),
        });
        lines.next_if(|line| line.starts_with('P'));
    }
    let is_layout_code = |spot: &LabelSpot| spot.justification >= 16;
    if terminals
        .iter()
        .any(|t| is_layout_code(&t.number) || is_layout_code(&t.name))
    {
        terminals.iter_mut().for_each(from_layout_codes);
    }
    terminals
}

/// Library generators write the terminals with the codes of a board: the mirror flags are 2 and 4, and a justification
/// has its horizontal place in the low four bits and its vertical place in the next four. Values from 16 exist only there.
fn from_layout_codes(terminal: &mut Terminal) {
    terminal.mirror >>= 1;
    for spot in [&mut terminal.number, &mut terminal.name] {
        let horizontal = [0, 4, 1].get(usize::from(spot.justification & 15));
        let vertical = [0, 8, 2].get(usize::from(spot.justification >> 4));
        spot.justification = horizontal.unwrap_or(&0) | vertical.unwrap_or(&0);
    }
}

/// `x y rotation justification`.
pub(super) fn label_spot(fields: &mut Fields<'_>) -> LabelSpot {
    LabelSpot {
        at: fields.point(),
        upright: upright(fields.number()),
        justification: fields.integer() as u8,
    }
}

/// All part types of a section. The header of a library also has the footprints, the units and the number of
/// attributes.
pub(super) fn part_types(lines: &mut Lines<'_>, library: bool) -> Vec<PartType> {
    let mut types = Vec::new();
    while let Some(line) = lines.next_filled() {
        types.push(part_type(line, lines, library));
    }
    types
}

fn part_type(line: &str, lines: &mut Lines<'_>, library: bool) -> PartType {
    let mut fields = Fields::new(line);
    let mut part = PartType {
        name: fields.word().to_owned(),
        ..PartType::default()
    };
    let mut attributes = 0;
    if library {
        let footprints = fields.word().split(':').filter(|name| !name.is_empty());
        part.footprints = footprints.map(str::to_owned).collect();
        fields.word();
        fields.word().clone_into(&mut part.family);
        attributes = fields.count();
    } else {
        fields.word().clone_into(&mut part.family);
    }
    fields.word();
    fields.word();
    // A library writes the pin map before the flags, a schematic the flags first.
    let flags = if library {
        fields.word();
        fields.integer()
    } else {
        fields.integer()
    };
    part.kind = special_kind(&part.name).unwrap_or(if flags & 3 == 1 {
        PartKind::Connector
    } else {
        PartKind::Part
    });
    lines.next_if(|line| line.starts_with("TIMESTAMP"));
    for _ in 0..attributes {
        let Some(line) = lines.next_if(|line| line.starts_with('"')) else {
            break;
        };
        part.attributes.push(attribute(line));
    }
    while let Some(line) = lines.next_if(|line| !line.trim().is_empty() && !starts_entry(line)) {
        part_type_line(&mut part, line, lines);
    }
    part
}

/// Whether a line starts the next part type. Some programs leave out the empty line between two of them.
fn starts_entry(line: &str) -> bool {
    let mut words = line.split_whitespace().skip(1);
    let family = |word: &str| word.len() <= 3 && number_free(word);
    match (words.next(), words.next(), words.next()) {
        // A schematic: the logic family, then numbers.
        (Some(a), Some(b), Some(c)) if family(a) && !number_free(b) && !number_free(c) => {
            !line.starts_with("GATE") && !line.starts_with("CONN")
        }
        // A library: the footprints, the units, then the logic family.
        (Some(_), Some("I" | "M"), Some(family)) => number_free(family),
        _ => false,
    }
}

fn number_free(word: &str) -> bool {
    !word.is_empty() && !starts_with_numbers(word, 1)
}

/// `"name" value`.
pub(super) fn attribute(line: &str) -> (String, String) {
    let mut fields = Fields::new(line);
    let name = fields.quoted().to_owned();
    (name, fields.rest().to_owned())
}

/// One line of a part type below its header, with the lines that belong to it.
fn part_type_line(part: &mut PartType, line: &str, lines: &mut Lines<'_>) {
    let mut fields = Fields::new(line);
    let word = fields.word();
    if let Some(decals) = word.strip_prefix("G:") {
        let swap = fields.integer();
        let gate = old_gate(decals, swap, fields.count(), lines);
        if matches!(part.kind, PartKind::Part) {
            part.gates.push(gate);
        } else {
            part.variants.extend(variant_of(&gate));
        }
        return;
    }
    match word {
        "GATE" => {
            let (decals, pins) = (fields.count(), fields.count());
            part.gates.push(Gate {
                swap: fields.integer(),
                decals: names(lines, decals),
                pins: gate_pins(lines, pins),
            });
        }
        "CONN" => {
            part.kind = PartKind::Connector;
            let (decals, pins) = (fields.count(), fields.count());
            part.variants = variants(lines, decals);
            part.gates.push(Gate {
                pins: gate_pins(lines, pins),
                ..Gate::default()
            });
        }
        "OFF" | "GND" | "PWR" => {
            part.kind = match word {
                "OFF" => PartKind::OffPage,
                "GND" => PartKind::Ground,
                _ => PartKind::Power,
            };
            let count = fields.count();
            part.variants = variants(lines, count);
        }
        // A supply repeats its nets here.
        "SIGPIN" if special_kind(&part.name).is_some() => {}
        "SIGPIN" => part.signal_pins.extend(signal_pin(fields.rest())),
        // Pins of the footprint that share a pin of the gate, such as `1,2,3`. The gate has the number without commas.
        _ if word.contains(',') => {
            for list in line.split_whitespace() {
                let joined = list.replace(',', "");
                let mut pins = part.gates.iter_mut().flat_map(|gate| &mut gate.pins);
                if let Some(pin) = pins.find(|pin| pin.number == joined) {
                    list.clone_into(&mut pin.number);
                }
            }
        }
        // The map of pin numbers to those of the footprint, which the sheets do not show.
        _ => {}
    }
}

/// The first decal of an old gate of a supply or an off-page reference.
fn variant_of(gate: &Gate) -> Option<Variant> {
    Some(Variant {
        decal: gate.decals.first()?.clone(),
        kind: gate.pins.first().map_or('U', |pin| pin.kind),
    })
}

fn names(lines: &mut Lines<'_>, count: usize) -> Vec<String> {
    let mut names = Vec::new();
    while names.len() < count {
        let Some(line) = lines.next_if(|line| !line.trim().is_empty()) else {
            break;
        };
        names.push(line.trim().to_owned());
    }
    names
}

fn first_letter(word: &str) -> char {
    word.chars().next().unwrap_or('U')
}

/// `decal kind [net]`.
fn variants(lines: &mut Lines<'_>, count: usize) -> Vec<Variant> {
    let variant = |line: String| {
        let mut fields = Fields::new(&line);
        Variant {
            decal: fields.word().to_owned(),
            kind: first_letter(fields.word()),
        }
    };
    names(lines, count).into_iter().map(variant).collect()
}

/// `number swap [kind] [name]`.
fn gate_pins(lines: &mut Lines<'_>, count: usize) -> Vec<GatePin> {
    let pin = |line: String| {
        let mut fields = Fields::new(&line);
        GatePin {
            number: fields.word().to_owned(),
            swap: fields.integer(),
            kind: first_letter(fields.word()),
            name: fields.rest().to_owned(),
        }
    };
    names(lines, count).into_iter().map(pin).collect()
}

/// `G:decal:decal swap pins`, then pins such as `1.0.U.NAME`, several on a line.
fn old_gate(decals: &str, swap: i64, count: usize, lines: &mut Lines<'_>) -> Gate {
    let mut pins = Vec::new();
    while pins.len() < count {
        let is_pins = |line: &str| {
            let first = line.split_whitespace().next();
            first.is_some_and(|word| word.contains('.') && !word.starts_with("G:"))
        };
        let Some(line) = lines.next_if(is_pins) else {
            break;
        };
        pins.extend(line.split_whitespace().map(old_pin));
    }
    pins.truncate(count);
    Gate {
        decals: decals
            .split(':')
            .filter(|d| !d.is_empty())
            .map(str::to_owned)
            .collect(),
        pins,
        swap,
    }
}

fn old_pin(word: &str) -> GatePin {
    let mut parts = word.splitn(4, '.');
    let mut part = || parts.next().unwrap_or_default();
    GatePin {
        number: part().to_owned(),
        swap: Fields::new(part()).integer(),
        kind: first_letter(part()),
        name: part().to_owned(),
    }
}

/// `number net`, or `number.width.net` in old files.
fn signal_pin(rest: &str) -> Option<(String, String)> {
    let mut words = rest.split_whitespace();
    let (first, second) = (words.next()?, words.next());
    if let Some(net) = second {
        return Some((first.to_owned(), net.to_owned()));
    }
    let mut parts = first.splitn(3, '.');
    let number = parts.next()?.to_owned();
    Some((number, parts.nth(1)?.to_owned()))
}
