# Capture schematics and symbol libraries

Reads a design (`.DSN`) into `Design::schematic` and a library (`.OLB`) into `Design::symbols`. The code is in
`src/orcad/capture/`; `src/compound.rs` reads the container.

## Sources

The record layouts come from the documents of OpenOrCadParser (MIT), from agni (Apache-2.0) and from facts in KiCad's
importer. The rules for nets, texts and places were found by comparing the samples below with the netlists, boards and
PDF files of their projects.

| Fact | How it was checked |
| --- | --- |
| Records, both framings | 110 files of the versions 1.1, 2.0, 2.1 and 3.2, read to their ends |
| Place, turn and mirror of parts | 99,212 pins: symbol and page agree on all |
| Nets | Netlists or boards of 11 designs, up to 2,327 nets |
| Text places, sizes and line breaks | PDF files of BeagleBone Black |

## Format facts

### Streams

- The container is an OLE compound file. `Library` holds the version, the fonts and the string table; `Cache` the
  symbols and packages that a design uses; `Packages/*` and `Symbols/*` those of a library; `Views/<folder>/Pages/*` the
  pages; `Views/<folder>/Schematic` the order of the pages; `Views/<root>/Hierarchy/Hierarchy` one record for each use
  of a part or block. The library stream names the topmost folder.
- The name of a page stream is short and lacks some letters. Only the page itself has the name that the order lists.
- `Library` starts with a text of 32 bytes, then the version as two 16 bit numbers.

### Records

- **Newer framing**, version 3 and later: a record starts with 1 to 5 prefixes (type `u8`, length `u32`, `u32` 0; the
  number depends on the type), then type `u8`, count `i16` and that many properties, then `FF E4 5C 39` and the length
  of a block to skip. A property is two indices into the string table, each `u32`.
- **Older framing**, before version 3: no prefixes and no mark. Indices are `u16`, and `FFFF` is no text. Version 1 also
  lacks the mode of a shown property.
- A text is a length `u16`, the bytes and a zero.
- A page lists title blocks, net records, net groups, the net table, wires and buses, parts and blocks, ports,
  supplies, off-page connectors, check marks, bus entries and drawings. Each supply and connector has 5 bytes behind it.
- The net table has a line for each name of a net, and none for a net without a name.

### Drawing

- One unit is a hundredth of an inch, Y down. The orientation has quarter turns in its bits 0 and 1 and the mirror in
  bit 2.
- An item with the place (0, 0) has its place in its first corner and its size in the second.
- The texts of a supply, port or connector count from the low corner of its box, not from its place.
- An alias stands on its place: that is the lower left corner of the text, also of one that reads upwards. All other
  texts hang from their upper left corner.
- A font height in units is also the distance of the lines. Letters are 0.96 of it. A return alone, without a line
  feed, is where the program broke a line to fit the box.
- A backslash behind each letter bars it. A name that starts with one backslash has it before each letter.
- In OpenCellular SYNC, a bitmap (47) holds a small preview followed by `~~CI_IMAGE~~`, a zero, a one-byte digit
  count, the file length in that many decimal digits and the file itself. The power tree has a PNG and the other
  picture a JPEG.

### Nets

- Off-page connectors join the pages of a folder. Ports join a folder with its block, and in the topmost folder they
  join pages. Supplies join the whole design. Letter case does not count.
- The program calls a net without a name `N` and the lowest number of its wires, five digits at least.
- The first of several supplies in the net table names their net.
- A bus joins a port line by line from the first to the last, so `D[0..1]` on `Q[1..0]` puts `D0` on `Q1`.
- `PACK_SHORT` with `(VCC,VCC2)(GND,GND2)` joins pins of a part by their names.
- A hidden supply pin is on the net with its name, but not one named `NC`.

## Requirements

### 1 File

- **LG-CAPTURE-1.1** A compound file with a library stream is a Capture file, whatever its name. The design has the
  program and the version as its source.
- **LG-CAPTURE-1.2** Loops and shared sectors in a damaged container end. All streams together give at most twice the
  length of the file.
- **LG-CAPTURE-1.3** Records are read in the older and the newer framing.
- **LG-CAPTURE-1.4** A record that cannot be read is skipped where the file has its length.
- **LG-CAPTURE-1.5** Pages of both framings give the same content.
- **LG-CAPTURE-1.6** A page that the design lists and the file lacks is told.

### 2 Libraries

- **LG-CAPTURE-2.1** Each part is a symbol with its pins, its first drawing, its footprint and its properties. Supplies,
  ports, connectors and title blocks of the library follow.
- **LG-CAPTURE-2.2** Each device of a package is a unit with its own pin numbers. A pin whose number is empty is called
  by its name, as in the netlists of the program.
- **LG-CAPTURE-2.4** A design can hold packages of one name from several libraries, with other pin numbers. A part has
  that of its own library, or if this lacks the unit, the one whose number of pins is the closest.
- **LG-CAPTURE-2.3** A pin without a length points inwards from the nearest side, the left and right ones first.

### 3 Drawings

- **LG-CAPTURE-3.1** Lines, rectangles, ellipses, arcs, polygons, polylines and curves have the points of the file.
- **LG-CAPTURE-3.2** They have its line style, line width and solid fill.
- **LG-CAPTURE-3.3** A text has the font, the size and the line breaks of the file.
- **LG-CAPTURE-3.4** A bitmap becomes a BMP file. A picture of another program is shown if a PNG, JPEG, GIF or BMP file
  is inside. In a bitmap or embedded object with a `~~CI_IMAGE~~` preview, use only the declared bytes of the
  picture after the preview. A damaged length or an unknown picture format gives `orcad.sch.picture`.
- **LG-CAPTURE-3.5** Barred letters of pin names become the bars of the model.

### 4 Pages and nets

- **LG-CAPTURE-4.1** A placed part has its designator, value, unit, properties and shown texts. The names of properties
  are the same in upper and lower case.
- **LG-CAPTURE-4.2** A wire with an alias, a supply, a port or a connector is on the net of that name.
- **LG-CAPTURE-4.3** A net without a name has the name that the program gives it in netlists.
- **LG-CAPTURE-4.4** The derived nets are those of the netlist of the program. Junctions, which the file lacks, follow
  from the net number of each wire.
- **LG-CAPTURE-4.5** A bus gives names to its lines. They are written as the bus is: `DATA0` is a line of `Data[7..0]`.
- **LG-CAPTURE-4.6** A name that is written in several ways is one net. It is told once and written in one way.
  This includes the names of hidden supply pins.
- **LG-CAPTURE-4.7** Bus ranges are written with two dots. As in Konium Designer's Capture importer, the ranges
  `[7:0]`, `[7-0]` and `[7..0]` agree before names are compared, including on ports, connectors and supplies.
  Reversing the order of the two numbers changes the range.
- **LG-CAPTURE-4.8** A block is a sheet symbol for the page of its folder. A block whose pages are in another file is
  told.
- **LG-CAPTURE-4.9** A folder with several pages behind a block gets a sheet that joins them: a box for each page.
- **LG-CAPTURE-4.10** Parts of a folder that is used several times have the designator of each use.
  The model has one value and one set of properties for a part, those of the first use. Others are told.
- **LG-CAPTURE-4.11** A bus that counts against a port joins it line by line.

### 5 Title blocks and borders

- **LG-CAPTURE-5.1** The title block is drawn, and its fields are kept under their names and those of the model.
- **LG-CAPTURE-5.2** Page number, page count, size and date come from the page where the title block has no value.
- **LG-CAPTURE-5.3** Dates are written as the program writes them.

### 6 Damaged files

- **LG-CAPTURE-6.1** No bytes make the reader panic or run without end. A symbol has at most 100,000 drawing
  primitives, counting the contents of nested vectors. Picture lengths must fit in the enclosing record even
  on a 32-bit target.
- **LG-CAPTURE-6.2** An item that cannot be read is told, and the rest of the page stays. The same goes for the
  records of a package or symbol.
- **LG-CAPTURE-6.3** Every placed item has a copy of its symbol. All copies together take at most 256 MiB, and what is
  left out is told.

## Diagnostics

| Code | Meaning |
| --- | --- |
| `orcad.sch.page` | A page could not be read |
| `orcad.sch.page-cut` | A page was read in part |
| `orcad.sch.page-missing` | The design lists a page that is not in the file |
| `orcad.sch.item` | Items of a page could not be read |
| `orcad.sch.hierarchy` | The tree of uses could not be read |
| `orcad.sch.block-missing` | The pages behind a block are not in the file |
| `orcad.sch.unused-pages` | No block leads to a folder, which is left out |
| `orcad.sch.symbol-missing` | A part has no symbol in the file |
| `orcad.sch.letter-case` | Names differ only in letter case |
| `orcad.sch.picture` | A picture cannot be shown |
| `orcad.sch.too-many-uses` | The hierarchy has more uses than the model takes |
| `orcad.sch.use-values` | Parts have other values or properties where their page is used again |
| `orcad.sch.too-much-drawn` | See 6.3 |
| `orcad.lib.symbol` | A symbol or package could not be read |
| `orcad.lib.no-symbol` | A part of a library has no symbol |
| `orcad.lib.convert` | The second drawing of a part is left out |

## Limits

Coordinates end at 4,000,000 units, buses at 1,024 lines, blocks at a depth of 64, records at 40, folders of the
container at 16. Dots are left out for a net with more than 3,000 wires on a page. All records together copy at most
256 MB of the string table.

## Known gaps

- Hatched areas are drawn empty. Windows metafiles are not shown.
- The second drawing of a part (Convert) is left out.
- Hidden `NC` pins of one part at the same place still join each other.
- A net name inside a folder that is used several times is told by its path, such as `/TILE-1/COLID0`; the program
  writes `COLID0_TILE-1`.
- Variants, the simulator's settings and design rule marks are not read.
