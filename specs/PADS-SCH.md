# PADS Logic schematics and libraries

Reads the text export (`.txt`) and the binary file (`.sch`) of PADS Logic into `Design::schematic`, and the libraries of
CAE decals (`.c`) and part types (`.p`) into `Design::symbols`. The code is in `src/pads/logic/`: `ascii/` and `binary/`
read a file into the types of `data.rs`, and `map/` turns those into the model. Both readers share one mapping.

## Sources

| Fact | Source and check |
| --- | --- |
| Terminals, justification, piece styles | The vendor's library format description of version 9.4 |
| Places of the fields in the binary file | The format description that comes with KiCad, compared with our own dumps |
| Meaning of the binary fields | 24 pairs of a binary file and its text export: no difference in any item |
| Heights of texts, mirrored texts, sheet sizes | PDF exports of public schematics |
| Height of capitals in the stroke font | The same share as in the boards of the program |
| Nets | The `*SIGNAL*` sections of the samples: 144 nets of three designs and all binary samples |

## Text files

- The first line is `*PADS-LOGIC-V9.0-CP1250*` or `*PADS-POWERLOGIC-V5.2*`, with the code page where there is one. A
  library has `*PADS-LIBRARY-SCH-DECALS-V9*` or `*PADS-LIBRARY-PART-TYPES-V9*`. Lengths are mils, Y up.
- `*SHT* number name parent-number parent-name` starts a sheet. Each has its own copy of the decals and part types.
- A text is `x y rotation justification height width [flag] [font]`, then its line. Bit 1 of the flag marks the name of
  a title field, which the sheet shows as its value. Bit 8 hides a label.
- Justification bits: 1 right, 2 top, 4 centre, 8 middle. Without 2 and 8 the text stands on its base line. In a text
  that runs upwards, 1 and 2 change places.
- The height of a text in a font is that of a whole line: ascent and descent.
- A piece is `KIND corners width style`; a library can have the layer before the style. Styles: 255, 1 and -1 solid, 0
  and -2 dashed, -3 dotted, -4 dash-dot, -5 dash-dot-dot. An arc corner has the start angle, the sweep in tenths of a
  degree (negative is clockwise) and two corners of the box of its circle.
- The numbers behind the name of a decal are the heights and widths of pin numbers and names, then the counts of labels,
  pieces, texts and terminals, then what is hidden: 1 designator, 2 part type, 8 pin names, 16 pin numbers.
- A terminal turns its pin decal first and mirrors it afterwards: 1 left to right, 2 top to bottom. Libraries from
  component search sites use the codes of a board instead: 2 and 4, and a justification with the horizontal place in the
  low and the vertical place in the high four bits. A justification from 16 tells them.
- A library does not hold the pin decals that the program brings along, such as `PIN`. The reader knows their leads.
- A backslash in a pin name starts or ends an overbar. Pin numbers without commas, such as `345`, are the list `3,4,5` when
  a later line of the part type says so.
- A part names its gate or connector pin, `U1-B` or `J1-3`, and the number of the alternate decal that it shows.
- A connection lists its ends, such as `U1-A.3`, `@@@O0` (reference), `@@@D0` (dot), and its corners.

## Binary files

- 32 bytes: `00 FE`, the version (13), zeros from 8 to 15 and from 20.
- 20 descriptors of 28 bytes with the number of records at 8 and of bytes at 12, the word `24h`, then tables 1 to 19.
- For each sheet the words 20, 5, 20, number, 0; 24 descriptors with the number of records at 12 and of bytes at 16;
  then 23 tables. The embedded objects follow.
- Coordinates are signed 16-bit numbers of 2 mils, on a sheet from 32000. Angles are tenths of a degree. Heights are mils.
- Tables hold records of one length, or strings that end with a zero. The lengths and places of the fields are the
  constants and the reader functions of `src/pads/logic/binary/`.
- The corners of buses and connections share one table, and only their start is stored. An end of a connection is a
  number with its class in the upper four bits: 2 reference, 3 dot, 4 bus, else a part. The pin is the one at its place.

## Requirements

### 1 File

- **LG-PSCH-1.1** Schematics and libraries are told by their header, and boards and other libraries are left alone. The
  design names the version and the program. A byte order mark, spaces and empty lines before a text header do not
  change its kind, version or declared code page. Konium Designer also accepts white space before PADS text headers.
- **LG-PSCH-1.2** Another version of the binary file is refused as not supported, and one that ends early as damaged.
- **LG-PSCH-1.3** Text is read in the code page that the header names: 1250, 1251 or 1252. Another is read as 1252 and
  told. A UTF-8 header (CP65001) is also recognised. An explicit legacy code page takes precedence even when the
  bytes would make a valid UTF-8 string.
- **LG-PSCH-1.4** A section that is not known, or a missing end mark, is told and does not stop the reader. What a text
  says is never a section, even when it is `*DNP*`. Only an `*END*` section ends the schematic. The same characters in
  a text or a comment do not prevent the warning `pads.sch.truncated`. A line starting with `*REMARK*` is
  literal text immediately after its position and a comment between records.
- **LG-PSCH-1.5** Damaged files and absurd numbers neither panic nor use more time or memory than the file explains.
  Items of a binary file that many others name again and again have a limit, with a note.

### 2 Sheets

- **LG-PSCH-2.1** Each sheet has its name, the paper and the title fields with its number. An unknown paper is told.
  Names can have spaces and numbers in them: the parent is the sheet whose number and name the line gives.
- **LG-PSCH-2.2** A text for a title field shows the value, or nothing when it has none.
- **LG-PSCH-2.3** Lines, polygons, circles and arcs keep their width and dash style.
- **LG-PSCH-2.4** Sheets below others are shown beside them, with a note that names the parent.
- **LG-PSCH-2.5** An embedded PNG, JPEG, GIF or bitmap is an image of its sheet. Other or damaged objects are told.

### 3 Parts

- **LG-PSCH-3.1** Gates and connector pins are units of one part, whose designator has no gate or pin.
- **LG-PSCH-3.2** Pins have the number, name, type, place, lead and swap group of the gate and its decal. Pins that the
  sheet does not show are hidden pins with their net, once for each part. A list of numbers is one pin with those pads.
- **LG-PSCH-3.3** The designator, the value, the footprint and the attributes are fields, placed and hidden as on the
  sheet.
- **LG-PSCH-3.4** A part turns first and mirrors afterwards, with its arcs.
- **LG-PSCH-3.5** A part shows the alternate decal that it names. If its wires do not end at the pins of that one, a decal
  whose name starts the same takes its place, and else the pins stand at the wire ends. Both are told.
- **LG-PSCH-3.6** Overbars of pin names are `~{…}`.
- **LG-PSCH-3.7** After four million drawn items the remaining symbols have only their pins, with a note.

### 4 Texts

- **LG-PSCH-4.1** Texts are readable from below or from the right, however their part is turned or mirrored.
- **LG-PSCH-4.2** A text without a font has the default font of the design. Capitals are as high as in the program.

### 5 Nets

- **LG-PSCH-5.1** The nets that follow from wires and names are those that the file states.
- **LG-PSCH-5.2** Supplies and off-page references are labels with their own drawing that name the net.
- **LG-PSCH-5.3** A bus has its width, its name and its members.
- **LG-PSCH-5.4** A net name right above its wire is a label on it, else a text. It can stand
  beside a tie dot too. One at a missing pin or dot is told.
- **LG-PSCH-5.5** Tie dots are junctions.
- **LG-PSCH-5.6** A wire end up to 5 mil from the pin that it names is moved to it. A larger gap is told and stays open.

### 6 Libraries

- **LG-PSCH-6.1** A decal that no part type of the file uses is a symbol. One without lines for its fonts, as
  before version 2005, can start with any piece or with a terminal.
- **LG-PSCH-6.2** A part type is a symbol with its gates as units, its footprints and attributes, also in the form
  before version 6. Each pin of a connector is a unit with the decal for its type. A gate whose decal is in another file has its pins on a plain box, with a note.

### 7 Binary files

- **LG-PSCH-7.1** The binary file gives the same sheets as its text export.

## Diagnostics

| Code | Severity | Meaning |
| --- | --- | --- |
| `pads.sch.code-page` | warning | The code page is not known |
| `pads.sch.section` | info | An unknown section |
| `pads.sch.truncated` | warning | No end mark |
| `pads.sch.paper` | info | The paper size is not known |
| `pads.sch.hierarchy` | info | Sheets below other sheets |
| `pads.sch.instances` | error | The sheets could not be listed |
| `pads.sch.other-decal` | info | Another decal is shown than the part names |
| `pads.sch.missing-decal` | warning | A symbol without its drawing |
| `pads.sch.too-large` | warning | More drawings than can be shown, or items that are named too often |
| `pads.sch.loose-name` | warning | A net name at a pin or tie dot that is not there |
| `pads.sch.loose-wire` | warning | A wire that misses its pin |
| `pads.sch.object`, `pads.sch.object-kind` | warning, info | A damaged embedded object, or one that is no picture |
| `pads.lib.missing-decal` | info | A part type whose decal is in another file |

## Known gaps

- Only version 13 of the binary file is read. Its texts are taken as code page 1252, and sheets below others are not told.
- No public binary sample has net names, so that table was only checked with a file that the tests build.
- Of the paper sizes in the binary file, `A` and `B` were checked. The others follow the order of the program's list.
- Embedded metafiles, such as those of drawing programs, are not shown.
- Pin names and numbers that stand in the usual place are drawn in the font of the viewer.
- `.c` and `.p` files are read one at a time. Joined in one file, part types find their decals.
- Pin decals of the program other than `PIN`, `PINB`, `PCLK`, `PCLKB`, `PINIEB`, `PINORB`, `PINSHORT` and `PINVRTS` have
  no lead in a library, and the circle or wedge of these is not drawn there.
