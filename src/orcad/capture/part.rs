//! Placed parts as symbols of the model, with their pins and texts.

use std::collections::BTreeMap;

use ecad_model::geometry::Text;
use ecad_model::schematic::{Field, FieldRole, Pin, PinDecoration, PinElectrical, SchSymbol};

use super::drawing::{Extent, Spot};
use super::lettering::{self, Purpose, with_bars};
use super::library::Library;
use super::nets::Spelling;
use super::page::{Part, PlacedPin};
use super::place::{self, Paper, Placement, UNIT};
use super::stream::{Properties, find};
use super::symbols::{Cache, Device, Mode, Package, Shown, Symbol, SymbolPin};

const CLOCK: u16 = 1 << 1;
const DOT: u16 = 1 << 2;
/// Marks a supply pin whose name is a net, unless the pin is drawn.
const SUPPLY: u16 = 1 << 7;
/// Distance of a pin name from the body.
const NAME_OFFSET: i64 = 5 * UNIT / 2;
/// Properties that the simulator shows beside parts, which are results and not of the design.
const RESULTS: [&str; 3] = ["BiasValue Power", "BiasValue Current", "BiasValue Voltage"];

/// What all items of a page need.
#[derive(Clone, Copy)]
pub(super) struct Context<'a> {
    pub library: &'a Library,
    pub cache: &'a Cache,
    pub paper: Paper,
}

/// The value of a property that an item shows, by its name.
pub(super) type Values<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The texts of the properties that an item shows, with their names.
pub(super) fn shown_texts(
    context: Context<'_>,
    origin: Spot,
    shown: &[Shown],
    values: Values<'_>,
) -> Vec<Field> {
    let mut fields = Vec::new();
    for item in shown {
        let is_result = RESULTS.iter().any(|r| r.eq_ignore_ascii_case(&item.name));
        if item.mode == Mode::Hidden || is_result {
            continue;
        }
        let value = values(&item.name).unwrap_or_default();
        let content = match item.mode {
            Mode::Name => item.name.clone(),
            Mode::NameAndValue => format!("{} = {value}", item.name),
            Mode::Value | Mode::Hidden => value,
        };
        if content.is_empty() {
            continue;
        }
        let corner = context.paper.point(origin.plus(item.at));
        let font = (item.font, Purpose::Property);
        let turns = u32::from(item.quarter_turns);
        let mut text = lettering::text(context.library, &content, corner, font, turns);
        text.style.color = lettering::color(u32::from(item.color));
        let name = item.name.clone();
        fields.push(Field {
            role: role(&name),
            name,
            text,
            show_name: false,
        });
    }
    fields
}

pub(super) fn role(name: &str) -> FieldRole {
    if name.eq_ignore_ascii_case("Part Reference") {
        FieldRole::Reference
    } else if name.eq_ignore_ascii_case("PCB Footprint") {
        FieldRole::Footprint
    } else {
        FieldRole::from_name(name)
    }
}

/// The electrical type of a pin.
fn electrical(code: u32) -> PinElectrical {
    match code {
        0 => PinElectrical::Input,
        1 => PinElectrical::Bidirectional,
        2 => PinElectrical::Output,
        3 => PinElectrical::OpenCollector,
        5 => PinElectrical::TriState,
        6 => PinElectrical::OpenEmitter,
        7 => PinElectrical::PowerIn,
        _ => PinElectrical::Passive,
    }
}

/// The step from a pin without a length into the body. The names of such pins are along the left and right edges
/// first, so a pin near a corner belongs to those.
fn inward(symbol: &Symbol, at: Spot) -> Spot {
    let Extent { low, high } = symbol.extent;
    let steps = [
        ((at.x - low.x).abs(), Spot::new(1, 0)),
        ((high.x - at.x).abs(), Spot::new(-1, 0)),
        ((at.y - low.y).abs(), Spot::new(0, 1)),
        ((high.y - at.y).abs(), Spot::new(0, -1)),
    ];
    let nearest = steps.into_iter().min_by_key(|(distance, _)| *distance);
    nearest.map_or(Spot::new(1, 0), |(_, step)| step)
}

/// Whether a pin is not drawn and joins the net of its name.
fn is_hidden(pin: &SymbolPin) -> bool {
    pin.outer == pin.inner && pin.shape & SUPPLY != 0
}

/// The names of the nets that hidden pins of a part join.
pub(super) fn hidden_supplies<'a>(cache: &'a Cache, part: &Part) -> impl Iterator<Item = &'a str> {
    let pins = symbol_of(cache, part).map_or(&[][..], |(symbol, _)| &symbol.pins);
    let hidden = pins.iter().filter(|pin| is_hidden(pin));
    let names = hidden.map(|pin| pin.name.as_str());
    names.filter(|name| !name.eq_ignore_ascii_case("NC"))
}

/// A pin of a symbol at its place. `number` is `None` for a pin without one.
fn pin(
    context: Context<'_>,
    placement: &Placement,
    symbol: &Symbol,
    source: &SymbolPin,
    number: Option<String>,
) -> Pin {
    let [outer, inner] =
        [source.outer, source.inner].map(|s| context.paper.point(placement.spot(s)));
    let length = (outer.x - inner.x).abs() + (outer.y - inner.y).abs();
    // The model has the direction towards the body, which a pin without a length does not say.
    let direction = if length > 0 {
        inner.angle_from(outer)
    } else {
        let inward = inward(symbol, source.outer);
        let target = Spot::new(source.outer.x + inward.x, source.outer.y + inward.y);
        context
            .paper
            .point(placement.spot(target))
            .angle_from(outer)
    };
    let is_hidden = is_hidden(source);
    let is_placeholder = source.name.starts_with("$PIN");
    Pin {
        number: number.unwrap_or_default(),
        name: if is_placeholder {
            String::new()
        } else {
            with_bars(&source.name)
        },
        position: outer,
        direction,
        length,
        electrical: if is_hidden && source.name.eq_ignore_ascii_case("NC") {
            PinElectrical::NoConnect
        } else {
            electrical(source.electrical)
        },
        decoration: match (source.shape & DOT != 0, source.shape & CLOCK != 0) {
            (false, false) => PinDecoration::Line,
            (true, false) => PinDecoration::Inverted,
            (false, true) => PinDecoration::Clock,
            (true, true) => PinDecoration::InvertedClock,
        },
        hidden: is_hidden,
        show_name: symbol.show_names && !is_placeholder,
        show_number: symbol.show_numbers && length > 0,
        name_offset: NAME_OFFSET,
        name_size: lettering::pin_text_height(context.library, Purpose::PinName),
        number_size: lettering::pin_text_height(context.library, Purpose::PinNumber),
        ..Pin::default()
    }
}

/// The body and the pins of a symbol as one unit of a part.
#[derive(Debug, Default)]
pub(super) struct Body {
    pub symbol: SchSymbol,
    /// The slot of each pin of the symbol.
    pub slots: Vec<usize>,
    pub lost_images: usize,
}

/// What a pin is called on the board. Netlists of the program call a pin with an empty number by its name.
fn number_or_name<'a>(number: &'a str, name: &'a str) -> &'a str {
    if number.is_empty() { name } else { number }
}

/// Draws a symbol. `device` has the numbers of its pins.
pub(super) fn body(
    context: Context<'_>,
    placement: &Placement,
    source: &Symbol,
    device: Option<&Device>,
    color: u32,
) -> Body {
    let color = if lettering::color(color).is_some() {
        color
    } else {
        source.color
    };
    let drawn = place::draw(context, placement, &source.primitives, color);
    let mut slots = Vec::new();
    let mut pins = Vec::new();
    let cost = source.pins.len().saturating_mul(size_of::<Pin>());
    let is_affordable = context.cache.budget.spend(cost);
    for from in source.pins.iter().filter(|_| is_affordable) {
        let number = match device.map(|d| d.numbers.get(from.slot)) {
            // The unit does not have this pin of the shared symbol.
            Some(Some(None)) => continue,
            Some(Some(Some(number))) => Some(number_or_name(number, &from.name).to_owned()),
            Some(None) | None => None,
        };
        pins.push(pin(context, placement, source, from, number));
        slots.push(from.slot);
    }
    let own_text = |text| Field {
        name: String::new(),
        text,
        role: FieldRole::Other,
        show_name: false,
    };
    Body {
        symbol: SchSymbol {
            position: context.paper.point(placement.origin),
            rotation: placement.rotation(),
            mirror_y: placement.is_mirrored,
            graphics: drawn.graphics,
            images: drawn.images,
            fields: drawn.texts.into_iter().map(own_text).collect(),
            pins,
            unit: 1,
            ..SchSymbol::default()
        },
        slots,
        lost_images: drawn.lost_images,
    }
}

/// How far the pins of a part are from where the symbol would have them, for the choice between symbols of one name.
fn misfit(placement: &Placement, symbol: &Symbol, placed: &[PlacedPin]) -> usize {
    let is_at = |pin: &PlacedPin| {
        let slot = pin.slot.unwrap_or(usize::MAX);
        let mut pins = symbol.pins.iter();
        pins.any(|p| p.slot == slot && placement.spot(p.outer) == pin.at)
    };
    placed.iter().filter(|pin| !is_at(pin)).count()
}

/// The symbol of a part. Of several with its name, the one whose pins are where the part has them.
pub(super) fn symbol_of<'a>(cache: &'a Cache, part: &Part) -> Option<(&'a Symbol, Placement)> {
    let placed = cache.symbols(&part.symbol).iter().map(|symbol| {
        let placement = Placement::of(part.at, part.orientation, symbol.extent);
        (symbol, placement)
    });
    placed.min_by_key(|(symbol, placement)| {
        let unlike = symbol.pins.len().abs_diff(part.pins.len());
        (misfit(placement, symbol, &part.pins), unlike)
    })
}

/// The package of a part. Several libraries can have one of its name, with other pin numbers: that of the part's own
/// library comes first, unless it does not have the unit.
fn package_of<'a>(cache: &'a Cache, part: &Part) -> Option<&'a Package> {
    let pins = part.pins.len();
    let packages = cache.packages(&part.package).iter();
    packages.min_by_key(|package| {
        let device = package.devices.get(part.unit);
        let unlike = device.map(|d| d.numbers.iter().flatten().count().abs_diff(pins));
        let is_other = !package.library.eq_ignore_ascii_case(&part.library);
        (unlike.is_none(), is_other, unlike)
    })
}

/// A name without its folders and its extension.
pub(super) fn stem(path: &str) -> &str {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

/// The properties of a part: its own, then those of its symbol and its package that it does not change.
fn properties(own: &Properties, inherited: [&Properties; 2]) -> BTreeMap<String, String> {
    let mut all: BTreeMap<String, String> = own.iter().cloned().collect();
    for (name, value) in inherited.into_iter().flatten() {
        if find(own, name).is_none() {
            all.entry(name.clone()).or_insert_with(|| value.clone());
        }
    }
    all
}

/// The property of this name. The program does not tell upper and lower case apart in it.
pub(super) fn property<'a>(all: &'a BTreeMap<String, String>, name: &str) -> Option<&'a String> {
    all.get(name).or_else(|| {
        let mut all = all.iter();
        let found = all.find(|(key, _)| key.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value)
    })
}

/// Joins the library and the name of a symbol.
pub(super) fn library_name(library: &str, name: &str) -> String {
    match stem(library) {
        "" => name.to_owned(),
        library => format!("{library}:{name}"),
    }
}

/// A placed part as a symbol. Its symbol can be missing from the file, which leaves its pins and texts.
/// `spelling` has the names of the nets that hidden pins join.
pub(super) fn placed(context: Context<'_>, part: &Part, spelling: &Spelling) -> Body {
    let package = package_of(context.cache, part);
    let device = package.and_then(|p| p.devices.get(part.unit));
    let none = Properties::new();
    let found = symbol_of(context.cache, part);
    let mut body = match found {
        Some((symbol, placement)) => {
            let mut body = body(context, &placement, symbol, device, u32::from(part.color));
            let mut inherited = [&symbol.properties, package.map_or(&none, |p| &p.properties)];
            let texts = inherited.into_iter().flatten();
            let cost = texts
                .map(|(name, value)| name.len() + value.len() + 64)
                .sum();
            if !context.cache.budget.spend(cost) {
                inherited = [&none; 2];
            }
            for pin in body.symbol.pins.iter_mut().filter(|pin| pin.hidden) {
                pin.name = spelling.of(&pin.name);
            }
            body.symbol.properties = properties(&part.properties, inherited);
            body
        }
        None => Body {
            symbol: SchSymbol {
                position: context.paper.point(part.at),
                unit: 1,
                properties: part.properties.iter().cloned().collect(),
                ..SchSymbol::default()
            },
            ..Body::default()
        },
    };
    settle_pins(context, part, device, &mut body);
    let symbol = &mut body.symbol;
    symbol.designator.clone_from(&part.reference);
    symbol.value.clone_from(&part.value);
    symbol.lib_id = library_name(&part.library, &part.package);
    symbol.uid = Some(part.id.to_string());
    symbol.unit = u32::try_from(part.unit).unwrap_or(0).saturating_add(1);
    symbol.unit_count = package.map_or(0, |p| u32::try_from(p.devices.len()).unwrap_or(0));
    let footprint = property(&symbol.properties, "PCB Footprint").cloned();
    let footprint = footprint.or_else(|| package.map(|p| p.footprint.clone()));
    symbol.footprint = footprint.filter(|f| !f.trim().is_empty());
    fields(context, part, symbol);
    body
}

/// Puts the pins where the page has them, which is what its wires meet, and adds those that the symbol lacks.
fn settle_pins(context: Context<'_>, part: &Part, device: Option<&Device>, body: &mut Body) {
    for (index, placed) in part.pins.iter().enumerate() {
        let slot = placed.slot.unwrap_or(index);
        let position = context.paper.point(placed.at);
        let known = body.slots.iter().position(|s| *s == slot);
        if let Some(pin) = known.and_then(|at| body.symbol.pins.get_mut(at)) {
            pin.position = position;
            continue;
        }
        let number = device.and_then(|d| d.numbers.get(slot)?.clone());
        body.symbol.pins.push(Pin {
            number: number.unwrap_or_default(),
            position,
            ..Pin::default()
        });
        body.slots.push(slot);
    }
}

/// The texts beside a part, and hidden ones for a designator and a value that are not shown.
fn fields(context: Context<'_>, part: &Part, symbol: &mut SchSymbol) {
    let values = |name: &str| {
        if role(name) == FieldRole::Reference {
            return Some(part.reference.clone());
        }
        if name.eq_ignore_ascii_case("Value") {
            return Some(part.value.clone());
        }
        let own = property(&symbol.properties, name);
        own.cloned().or_else(|| match role(name) {
            FieldRole::Footprint => symbol.footprint.clone(),
            _ => None,
        })
    };
    let fields = shown_texts(context, part.at, &part.shown, &values);
    let fields = with_kept(fields, symbol);
    symbol.fields.extend(fields);
}

/// Which device of its package a part is, by the name of the unit.
pub(super) fn unit_of(cache: &Cache, part: &Part, unit: &str) -> Option<usize> {
    if unit.is_empty() {
        return None;
    }
    let devices = &package_of(cache, part)?.devices;
    devices
        .iter()
        .position(|d| d.unit.eq_ignore_ascii_case(unit))
}

/// Adds a designator and a value that are not shown, as fields that are not drawn.
pub(super) fn with_kept(mut fields: Vec<Field>, symbol: &SchSymbol) -> Vec<Field> {
    let kept = [
        ("Part Reference", FieldRole::Reference, &symbol.designator),
        ("Value", FieldRole::Value, &symbol.value),
    ];
    for (name, role, value) in kept {
        if value.is_empty() || fields.iter().any(|f| f.role == role) {
            continue;
        }
        let mut text = Text::new(value, symbol.position);
        text.visible = false;
        fields.push(Field {
            name: name.to_owned(),
            text,
            role,
            show_name: false,
        });
    }
    fields
}

#[cfg(test)]
mod tests {
    use ecad_model::schematic::SchSymbol;

    use super::super::drawing::{Figure, Inside, Primitive, Spot};
    use super::super::library::Library;
    use super::super::nets::Spelling;
    use super::super::page::PlacedPin;
    use super::super::place::Paper;
    use super::super::symbols::{Cache, Device, Package, Symbol, SymbolPin};
    use super::{Context, Part, SUPPLY, hidden_supplies, number_or_name, package_of, placed};

    #[test]
    fn a_pin_with_an_empty_number_has_its_name() {
        // LG-CAPTURE-2.2
        assert_eq!(number_or_name("", "7"), "7");
        assert_eq!(number_or_name("A1", "VCC"), "A1");
    }

    /// A design with one symbol and the parts of it.
    fn placed_with(cache: &Cache, part: &Part, spelling: &Spelling) -> SchSymbol {
        let library = Library::default();
        let context = Context {
            library: &library,
            cache,
            paper: Paper::default(),
        };
        placed(context, part, spelling).symbol
    }

    #[test]
    fn a_hidden_pin_is_on_the_net_whatever_the_letter_case() {
        // LG-CAPTURE-4.6
        let mut cache = Cache::default();
        let pin = |name: &str, shape| SymbolPin {
            name: name.to_owned(),
            shape,
            electrical: 7,
            ..SymbolPin::default()
        };
        cache.add_symbol(Symbol {
            name: "GATE".to_owned(),
            pins: vec![pin("Vcc", SUPPLY), pin("In", 0), pin("NC", SUPPLY)],
            ..Symbol::default()
        });
        let part = Part {
            symbol: "GATE".to_owned(),
            ..Part::default()
        };
        assert_eq!(hidden_supplies(&cache, &part).collect::<Vec<_>>(), ["Vcc"]);
        let mut spelling = Spelling::default();
        spelling.add("VCC");
        spelling.add("IN");
        let pins = placed_with(&cache, &part, &spelling).pins;
        let names: Vec<_> = pins.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["VCC", "In", "NC"]);
    }

    #[test]
    fn copies_of_a_symbol_end_at_the_limit() {
        // LG-CAPTURE-6.3
        let mut cache = Cache::default();
        cache.add_symbol(Symbol {
            name: "LOGO".to_owned(),
            primitives: vec![Primitive {
                figure: Figure::Polyline(vec![Spot::default(); 1 << 20]),
                line_style: 0,
                line_width: 0,
                inside: Inside::Empty,
            }],
            ..Symbol::default()
        });
        let part = Part {
            symbol: "LOGO".to_owned(),
            ..Part::default()
        };
        let drawn = || {
            placed_with(&cache, &part, &Spelling::default())
                .graphics
                .len()
        };
        let counts: Vec<_> = (0..6).map(|_| drawn()).collect();
        assert_eq!(counts, [1, 1, 1, 0, 0, 0]);
        assert!(cache.budget.is_spent());
    }

    #[test]
    fn a_footprint_is_found_in_any_letter_case() {
        // LG-CAPTURE-4.1
        let part = Part {
            properties: vec![("PCB FOOTPRINT".to_owned(), "R0402".to_owned())],
            ..Part::default()
        };
        let symbol = placed_with(&Cache::default(), &part, &Spelling::default());
        assert_eq!(symbol.footprint.as_deref(), Some("R0402"));
    }

    #[test]
    fn a_part_has_the_package_of_its_own_library() {
        // LG-CAPTURE-2.4
        let mut cache = Cache::default();
        for (library, numbers) in [("OLD.OLB", ["2", "1"]), ("NEW.OLB", ["1", "2"])] {
            cache.add_package(Package {
                name: "INDUCTOR".to_owned(),
                library: library.to_owned(),
                devices: vec![Device {
                    numbers: numbers.map(|n| Some(n.to_owned())).to_vec(),
                    ..Device::default()
                }],
                ..Package::default()
            });
        }
        let first_number = |library: &str| {
            let part = Part {
                package: "INDUCTOR".to_owned(),
                library: library.to_owned(),
                pins: vec![PlacedPin::default(), PlacedPin::default()],
                ..Part::default()
            };
            package_of(&cache, &part).unwrap().devices[0].numbers[0].clone()
        };
        assert_eq!(first_number("new.olb").as_deref(), Some("1"));
        assert_eq!(first_number("OLD.OLB").as_deref(), Some("2"));

        // Its own library goes before the number of pins, which the page can lack.
        let part = |unit| Part {
            package: "INDUCTOR".to_owned(),
            library: "OWN.OLB".to_owned(),
            pins: vec![PlacedPin::default(); 2],
            unit,
            ..Part::default()
        };
        cache.add_package(Package {
            name: "INDUCTOR".to_owned(),
            library: "OWN.OLB".to_owned(),
            devices: vec![Device {
                numbers: vec![Some("A".to_owned()); 3],
                ..Device::default()
            }],
            ..Package::default()
        });
        let library = |unit| package_of(&cache, &part(unit)).map(|p| p.library.as_str());
        assert_eq!(library(0), Some("OWN.OLB"));
        // One without the unit does not.
        cache.add_package(Package {
            name: "INDUCTOR".to_owned(),
            library: "TWO.OLB".to_owned(),
            devices: vec![Device::default(); 2],
            ..Package::default()
        });
        let library = |unit| package_of(&cache, &part(unit)).map(|p| p.library.as_str());
        assert_eq!(library(1), Some("TWO.OLB"));
    }
}
