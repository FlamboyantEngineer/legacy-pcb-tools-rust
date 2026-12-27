# Specifications

Each file specifies one format: what is accepted, how it maps into the design model
([`ecad-model`](https://github.com/FlamboyantEngineer/pcb-viewer-rust/tree/main/crates/ecad-model)), the notes a reader
leaves and the known gaps. None of the binary formats has an official description, so the files also hold the facts
about them. A requirement has an id, `LG-<AREA>-<n>.<m>`, which a test names. A change of behaviour updates its
requirement and its tests in the same pull request.

| File | Area | Id | Main tests |
| --- | --- | --- | --- |
| [ALLEGRO.md](ALLEGRO.md) | Allegro and OrCAD PCB Editor: `.brd`, `.dra` | `LG-ALLEGRO` | `tests/allegro/` |
| [CAPTURE.md](CAPTURE.md) | OrCAD Capture: `.dsn`, `.olb` | `LG-CAPTURE` | `tests/capture.rs` |
| [EAGLE.md](EAGLE.md) | EAGLE files, XML and binary | `LG-EAGLE` | `src/eagle/` |
| [EAGLE-PCB.md](EAGLE-PCB.md) | EAGLE boards and footprints: `.brd`, `.lbr` | `LG-EPCB` | `tests/eagle_board.rs` |
| [EAGLE-SCH.md](EAGLE-SCH.md) | EAGLE schematics and symbols: `.sch`, `.lbr` | `LG-ESCH` | `tests/eagle_sch.rs` |
| [PADS-PCB.md](PADS-PCB.md) | PADS Layout: `.pcb`, `.asc`, `.d` | `LG-PPCB` | `tests/pads_layout*.rs` |
| [PADS-SCH.md](PADS-SCH.md) | PADS Logic: `.sch`, `.txt`, `.c`, `.p` | `LG-PSCH` | `tests/pads_logic*.rs` |

## Conventions

Files are taken from memory. No function opens a file, uses the network or a clock, or runs a program, and the crate
builds for `wasm32-unknown-unknown`. Lengths are integer nanometres with Y up. Angles are degrees, counter-clockwise.

- **LG-CORE-1.1** The content says what a file is. The name decides only where the content does not: two programs use
  `.brd`, and three use `.sch`.
- **LG-CORE-1.2** A file of another format is refused with `Error::UnknownFormat`, a version that is not supported with
  `Error::UnsupportedVersion` and a file that cannot be opened with `Error::Damaged`.
- **LG-CORE-1.3** Damaged input never panics. A reader gives what it could read with a note, or an error.
- **LG-CORE-1.4** Text is UTF-8 where it is valid UTF-8, and Windows-1252 otherwise, unless the file names a code page.
- **LG-CORE-1.5** What a reader left out is in `Design::diagnostics`, once for each code, with the number of times and
  the items. A code reads `format.document.what` and stays the same between versions.
