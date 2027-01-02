# Legacy PCB Tools Rust

[![CI](https://github.com/FlamboyantEngineer/legacy-pcb-tools-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/FlamboyantEngineer/legacy-pcb-tools-rust/actions/workflows/ci.yml)

A Rust library that opens the boards, schematics and libraries of OrCAD, EAGLE and PADS. It returns the same
[`ecad-model`](https://github.com/FlamboyantEngineer/pcb-viewer-rust) design that the KiCad and Altium readers of this
family produce, so these files show in the same 2D, 3D and schematic views. It only reads. It works on bytes in memory,
has no unsafe code and also runs in a browser (WebAssembly).

<img src="docs/images/lab.webp" width="860" alt="The lab: a list of open source projects on the left, the Parallella board with red top copper, green inner planes and yellow silkscreen in the middle, and its layers on the right">

*The Parallella board, read from its Allegro file, in the [lab](lab/README.md).*

| | |
| --- | --- |
| <img src="docs/images/board-3d.webp" width="420" alt="The Parallella board in 3D: green solder mask, white silkscreen, and dark blocks as high as the parts"> | <img src="docs/images/schematic.webp" width="420" alt="The first sheet of the PyPortal schematic: a microcontroller, memory, a USB socket and the title block"> |
| The same board in 3D. The heights of the parts are in the file. | A sheet of the Adafruit PyPortal, from its EAGLE file. |
| <img src="docs/images/pads.webp" width="420" alt="The top of a dense board with red copper and green inner planes around a large processor"> | <img src="docs/images/net.webp" width="420" alt="One net in full colour on a dimmed board"> |
| The OpenCellular LTE baseband board, from a binary PADS file. | One net of the OpenCellular SYNC board, from its Allegro file. |

[Whose boards these are, and their licences](docs/images/README.md).

## What it reads

| Format | Files | Versions | Not read |
| --- | --- | --- | --- |
| Allegro, OrCAD PCB Editor | Boards `.brd`, footprints `.dra` | 16.0 to 19.0 (16.0, 16.1 and 16.4 were not tried: no sample) | Older than 16, 3D models, clearances in negative planes. Hatched copper is solid |
| OrCAD Capture | Designs `.dsn`, symbol libraries `.olb` | File versions 1.1 to 3.2 | Pictures stored as metafiles, the second (De Morgan) view of a part |
| EAGLE | Boards `.brd`, schematics `.sch`, libraries `.lbr` | XML (6 and newer) and binary (3 to 5; 3 was not tried) | Copper pours show as outlines: the files hold no filled copper |
| PADS Layout | Boards `.pcb` and `.asc`, decals `.d` | ASCII from version 3, and binary files of versions 2017 to 2027 (hexadecimal, inside the file) | Binary libraries `.pt9`, `.ld9`. A binary board lacks attributes, net classes, jumpers, test points and the types of planes |
| PADS Logic | Schematics `.sch` and `.txt`, symbols `.c`, part types `.p` | ASCII, and version 13 of the binary file | Other binary versions |

A board gives layers, stack-up, footprints with pads and heights, tracks, vias, copper areas, nets, texts, drawings and
the outline. A schematic gives sheets, symbols with pins and values, wires, buses, labels, hierarchy and the nets that
follow. What a reader left out is in the notes of the design. The [specifications](specs/README.md) list everything.

## How well it reads

The nets of a board and of its schematic come from two files with nothing in common but the design, so this library reads
both and compares which pins each net joins:

| Project | Board | Schematic | Equal nets |
| --- | --- | --- | --- |
| Parallella | Allegro | Capture | 550 of 550 |
| BeagleBone AI | Allegro | Capture | 595 of 595 |
| CutiePi | Allegro | Capture | 241 of 241 |
| OpenCellular SYNC | Allegro | Capture | 174 of 174 |
| OpenCellular power unit | Allegro | Capture | 684 of 684 |
| Avalon | Allegro | Capture | 115 of 115 |
| OpenCellular LTE baseband | PADS, binary | Capture | 981 of 982 |
| iCub MC2-PLUS | PADS, binary | Capture | 202 of 209; the schematic is of another revision |
| SparkFun RTK Surveyor | EAGLE | EAGLE | 95 of 95 |
| Adafruit PyPortal | EAGLE | EAGLE | 75 of 75 |
| SparkFun OpenLog | EAGLE, binary | EAGLE, binary | 17 of 17 |

The tracks, vias, copper areas and parts of the BeagleBone AI and CutiePi also equal the text exports of those boards.
No file was compared on screen with the program that made it.

## Install

The crate is not on crates.io. It finds the design model in a checkout beside it:

```sh
git clone https://github.com/FlamboyantEngineer/pcb-viewer-rust
git clone https://github.com/FlamboyantEngineer/legacy-pcb-tools-rust
```

In a project beside them:

```toml
[dependencies]
legacy-pcb-tools = { path = "../legacy-pcb-tools-rust" }
ecad-model = { path = "../pcb-viewer-rust/crates/ecad-model" }
```

Rust 1.95 or newer. One crate comes from crates.io: `roxmltree`, for the XML of EAGLE.

## Use

```rust
use legacy_pcb_tools::read_any;

let sheet = std::fs::read("tests/samples/pads-logic/blinker.txt").unwrap();
let design = read_any("blinker.txt", &sheet).unwrap();
for note in &design.diagnostics {
    println!("{}: {}", note.code, note.message);
}
assert_eq!(design.schematic.unwrap().sheets.len(), 2);
```

A board is in `Design::board`, a schematic in `Design::schematic`, and what a library holds in `Design::footprints` and
`Design::symbols`. `identify` says what a file is without reading it.

## Lab

The [lab](lab/README.md) opens eleven open source projects, and any file you drop on it, in the views of `pcb-viewer-rust`:

```sh
python3 lab/fetch.py
cargo run --release -p legacy-pcb-lab
```

## Licence

MIT or Apache-2.0, as you prefer: [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE). Samples and sources of
format facts are in [THIRD-PARTY.md](THIRD-PARTY.md). OrCAD, Allegro, EAGLE and PADS are trademarks of their owners, who
have no part in this library.
