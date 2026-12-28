//! The cross-section of the board.

use ecad_model::Coord;
use ecad_model::layer::{StackEntry, StackMaterial};

use super::Reader;
use super::blocks::{Block, definition_words, kind};

/// The kind of a data block that holds one layer of the stack, before 17.2.
const LAYER_RECORD: u16 = 0x518;
/// The code of the table that holds the stack, from 17.2 on.
const STACK_TABLE: u16 = 0x10;

/// One row of the cross-section.
struct Row {
    place: u32,
    /// The copper layer, counted from the top.
    copper: usize,
    is_copper: bool,
    material: String,
    thickness: Coord,
    dielectric_constant: f64,
    loss_tangent: f64,
}

impl Reader<'_> {
    pub(super) fn read_stackup(&mut self) {
        let mut rows = self.stack_rows();
        rows.sort_by_key(|row| row.place);
        let mut dielectrics = 0;
        for row in rows {
            let layer = self.layers.copper(row.copper).filter(|_| row.is_copper);
            let (material, name) = if let Some(layer) = layer {
                (StackMaterial::Copper, self.layers.name(layer))
            } else {
                dielectrics += 1;
                let name = format!("Dielectric {dielectrics}");
                (StackMaterial::Dielectric, name)
            };
            let known = |number: f64| {
                (layer.is_none() && number > 0.0 && number.is_finite()).then_some(number)
            };
            self.board.stackup.push(StackEntry {
                layer,
                material,
                thickness: row.thickness,
                name,
                dielectric_constant: known(row.dielectric_constant),
                loss_tangent: known(row.loss_tangent),
                substance: row.material,
                ..StackEntry::default()
            });
        }
        let total: Coord = self.board.stackup.iter().map(|row| row.thickness).sum();
        if total > 0 {
            self.board.thickness = total;
        }
    }

    /// The layers of copper and between it. The air above and below is none.
    fn stack_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for block in self.db.blocks() {
            match (block.kind, block.half(2)) {
                (kind::BLOB, LAYER_RECORD) => rows.extend(row_of_record(&block)),
                (kind::DEFINITIONS, STACK_TABLE) => self.rows_of_table(&block, &mut rows),
                _ => {}
            }
        }
        rows
    }

    fn rows_of_table(&self, table: &Block<'_>, rows: &mut Vec<Row>) {
        let first = 7 + self.db.wide() + self.db.wider();
        let each = definition_words(usize::from(STACK_TABLE), self.db.release).unwrap_or(1);
        // Release 18 has one more word before the numbers.
        let more = usize::from(self.db.release >= 180);
        for at in (first..table.len_words()).step_by(each) {
            let [copper, kind, place, _] = table.word(at + 1).to_le_bytes();
            // 0 is air, or an unused row.
            if !(1..=3).contains(&kind) {
                continue;
            }
            rows.push(Row {
                place: u32::from(place),
                copper: usize::from(copper),
                is_copper: kind != 2,
                material: self.db.string(table.word(at + 10)).unwrap_or_default(),
                thickness: from_metres(table.float(at + 15 + more)),
                dielectric_constant: table.float(at + 21 + more),
                loss_tangent: table.float(at + 23 + more),
            });
        }
    }
}

/// A layer as a record of texts of 20 characters each.
fn row_of_record(block: &Block<'_>) -> Option<Row> {
    let text = |n: usize| String::from_utf8_lossy(block.text(n, 20)).trim().to_owned();
    let is_copper = match text(30).as_str() {
        "CONDUCTOR" | "PLANE" => true,
        "DIELECTRIC" => false,
        _ => return None,
    };
    Some(Row {
        place: block.word(4),
        copper: usize::from(block.half(12)),
        is_copper,
        material: text(5),
        thickness: thickness(&text(10)),
        dielectric_constant: text(25).parse().unwrap_or(0.0),
        loss_tangent: 0.0,
    })
}

/// A thickness as the file writes it: metres as a plain number, or the number and the unit that a person typed.
fn thickness(text: &str) -> Coord {
    let text = text.trim();
    let value = text.trim_end_matches(char::is_alphabetic);
    let unit = text.strip_prefix(value).unwrap_or_default();
    let number: f64 = value.trim_end().parse().unwrap_or_default();
    let metres = match unit.to_ascii_uppercase().as_str() {
        "" | "M" => 1.0,
        "MIL" | "MILS" => 25.4e-6,
        "IN" | "INCH" | "INCHES" => 25.4e-3,
        "MM" => 1e-3,
        "CM" => 1e-2,
        "UM" | "µM" | "μM" | "MICRON" | "MICRONS" => 1e-6,
        _ => return 0,
    };
    from_metres(number * metres)
}

/// Nanometres. A layer of more than a decimetre is none, but the noise of a damaged file.
fn from_metres(metres: f64) -> Coord {
    if (0.0..0.1).contains(&metres) {
        (metres * 1e9).round() as Coord
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::thickness;

    #[test]
    fn layer_units_can_touch_the_number() {
        // LG-ALLEGRO-2.5
        for text in [
            "35um",
            "35 µm",
            "0.035mm",
            "3.5e-5",
            "3.5e-5 m",
            "35 MICRONS",
        ] {
            assert_eq!(thickness(text), 35_000, "{text}");
        }
        assert_eq!(thickness("1.4mil"), 35_560);
        assert_eq!(thickness("0.002 oz"), 0);
        assert_eq!(thickness("0.01x"), 0);
    }
}
