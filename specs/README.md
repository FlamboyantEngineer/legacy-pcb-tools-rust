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

## Designs among files

None of the programs keeps a file that says which board belongs to which schematic.

- **LG-CORE-2.1** `find_designs` finds every board, schematic and library of these formats among other files, by content.
  A library of PADS is one under any candidate name. The endings `.olb` and `.dra` distinguish libraries only for
  Capture and Allegro respectively. A probe ending in the middle of a possible PADS header or beginning with a
  binary Allegro release word whose first byte is `(` still goes to identification. A binary PADS header counts
  even under the name of a text export.
  Text files whose first bytes are not those of PADS are not read further, and a file of another program with one of these
  endings is passed over.
- **LG-CORE-2.2** A board and a schematic are one design when they have one name in one folder; or one name in folders of
  which one is inside the other, when no other board or schematic has the name; or when they are the only board and
  the only schematic in their folder. These rules apply in that order, taking the first compatible unused schematic
  in path order for each board. Counts include files already matched in an earlier rule.
- **LG-CORE-2.3** EAGLE files go with EAGLE files only. A PADS board can go with a Capture schematic.
- **LG-CORE-2.4** `open_design` gives a pair as one design. Its source is that of the board. Its variants are those of
  the board followed by any new names from the schematic, ignoring ASCII case. If one of the two cannot be
  opened, the other one is given with the note `legacy.design.file`. If neither can, it is an error.
- **LG-CORE-2.5** Without `DesignOptions::board` the board of a pair is not read.
- **LG-CORE-2.6** A damaged design is found as what it was, and `open_design` says what is wrong with it. A file that
  cannot be read is found when its name is one that only these programs use: `.brd`, `.dra`, `.dsn`, `.olb`, `.lbr`.

## Lab

- **LG-LAB-1.1** Of several requests for files only the last one counts, however late the others arrive.
- **LG-LAB-2.1** A net has the same name on the board and in the schematic. `RESET` and `/RESET` are two nets.
- **LG-LAB-2.2** What is picked on the board brings up the sheet that has its part and its net, then one with the part, then
  one with the net.
- **LG-LAB-2.3** A part without a designator cannot be picked.
