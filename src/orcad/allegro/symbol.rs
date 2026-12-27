//! Package symbols: the drawing of one footprint, with the pins on the drawing itself.

use ecad_model::board::{Component, Pad};

use super::blocks::{List, kind};
use super::parts::PinPlace;
use super::{Reader, degrees};

impl Reader<'_> {
    /// Reads the drawing as one part in the origin.
    pub(super) fn read_symbol(&mut self, file_name: &str) {
        let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
        let name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        self.board.components.push(Component {
            footprint: name.to_owned(),
            models: self.symbol_models(),
            ..Component::default()
        });
        self.read_padstacks();
        self.read_pins();
        self.read_copper();
        self.read_artwork();
    }

    /// The properties of the drawing are those of the footprint.
    fn symbol_models(&self) -> Vec<ecad_model::board::Model3d> {
        let lists = [List::Fields, List::MoreFields].map(|list| self.db.list_head(list));
        let models = lists.into_iter().map(|head| self.db.models(head, 0));
        models.flatten().take(1).collect()
    }

    fn read_pins(&mut self) {
        for block in self.blocks_of(kind::DRAWING_PIN) {
            let place = PinPlace {
                position: self.db.point(&block, 6),
                rotation: degrees(block.int(13)),
                padstack: block.word(8),
            };
            let number = self.pin_number(block.word(10), block.key());
            self.add_pad(0, &place, |pad| Pad { number, ..pad });
        }
    }

    /// The number of a pin is its first text.
    fn pin_number(&self, texts: u32, pin: u32) -> String {
        let text = self.db.chain(texts, pin).find(|b| b.kind == kind::TEXT);
        let string = text.and_then(|text| self.db.string_of(&text));
        string.unwrap_or_default().trim().to_owned()
    }
}
