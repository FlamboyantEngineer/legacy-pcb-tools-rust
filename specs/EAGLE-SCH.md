# EAGLE schematics and symbols

Reads `<schematic>` of a `.sch` file into `Design::schematic` and the symbols of a `.lbr` library into
`Design::symbols`. The code is in `src/eagle/schematic/`. It works on the element tree of `src/eagle/tree.rs`, so it
serves the XML files of version 6 and later, and the binary files before as far as they give the same tree.

## Sources

The format description is `eagle.dtd`, which comes with EAGLE. Where it says nothing, the rules below were found by
comparing schematics with the `<signal>` elements of their boards, and drawings with the PDF exports of EAGLE.

| Fact | How it was checked |
| --- | --- |
| Names of nets and parts, implied power pins | Signals of 187 boards (12,853 nets), all the same |
| Default value of a part | About 12,900 parts of these boards |
| `MR90` turns first and mirrors afterwards | Ends of wires at the pins of about 2,400 symbols |
| Readable text, flags, pad names such as `7*3` | PDF exports of three designs |

## Format facts

- Coordinates are millimetres, Y up, angles counter-clockwise. Names of parts and attributes ignore letter case.
- A `rot` attribute is `[S][M]R<degrees>`: turn, then mirror about the Y axis. `S` keeps text upside down.
- Defaults: pin direction `io`, length `long` (7.62 mm; `middle` 5.08, `short` 2.54, `point` 0), visible `both`; text
  aligned at the bottom left; attribute display `value`; a frame has all four borders, 3.81 mm wide.
- A net lists its pins (`pinref`) and module ports (`portref`). Wires, junctions and labels only draw it.
- Nets with one name are one net on all sheets, with or without a label.
- A `pwr` pin that no net lists is on the net with its name, also when its gate is on no sheet. The name of a pin ends
  before `@`, which tells pins with one name apart.
- Inside a name, `!` starts and ends an overline and `\` escapes. A `,` ends it too.
- Inside a module instance `A`, the net `N` is `A:N` and the part `R1` is `A:R1`. A net at a port has the name of the
  outer net. With an `offset` of 100 the part is `R101`; its nets still are `A:N`.
- A port stands on the edge of the module's box at `coord` from the middle of its side. The net meets it 5.08 mm outside.

## Requirements

### 1 File

- **LG-ESCH-1.1** Each `<sheet>` is a sheet, named after its description or its number. The title block has the name of
  the file, the number of the sheet and the attributes of the schematic.
- **LG-ESCH-1.2** A part or a pin that the file does not explain is left out and told in a diagnostic.

### 2 Parts

- **LG-ESCH-2.1** Each instance is a symbol with the designator, the value, the package and the attributes of its part.
- **LG-ESCH-2.2** Each gate of a device set is a unit, in the order of the file.
- **LG-ESCH-2.3** A pin has all pads that the device connects it to. The number shown is the first with the count after
  it, `7*3`.
- **LG-ESCH-2.4** A device name has the technology in the place of `*` and the device in the place of `?`; both stand at
  the end when the set does not place them. A part without a value has this name as its value, unless the set waits for
  the value of the user: then it is empty.
- **LG-ESCH-2.5** The description is the first line of the text, without HTML.

### 3 Places

- **LG-ESCH-3.1** Pins and drawings of an instance are where EAGLE draws them, to the nanometre.
- **LG-ESCH-3.2** A rotation turns first and mirrors afterwards, also when one is inside another.

### 4 Symbols

- **LG-ESCH-4.1** A pin keeps its direction, its length and what `visible` shows of it.
- **LG-ESCH-4.2** The functions `dot`, `clk` and `dotclk` are the marks for inverted and clock pins. Pin directions become
  electrical types.
- **LG-ESCH-4.3** A part with a `sup` pin and no package is a power symbol. It names the net that it is on, and is in no
  bill of materials and on no board.
- **LG-ESCH-4.4** `>NAME`, `>VALUE`, `>PART`, `>GATE` and attributes show their values. `>NAME` has the gate behind it when
  the set has several and the name of the gate has no `$`. A placeholder without a value is not shown.
- **LG-ESCH-4.5** Attributes of an instance stand at their own places. A smashed instance hides the others.
- **LG-ESCH-4.6** Overlines become `~{...}`, and `@` with what follows is no part of a pin name.

### 5 Nets

- **LG-ESCH-5.1** The nets are those of the file: the pins of each net on all sheets, no more and no less.
- **LG-ESCH-5.2** Implied power pins are on their nets. The pins of gates on no sheet are hidden pins of the first gate
  that is on one.
- **LG-ESCH-5.3** Each piece of a net without a label gets a hidden one with the full name.
- **LG-ESCH-5.4** Where a wire, a pin or a label touches another net, one of them moves aside by up to two nanometres in
  each direction, since a viewer connects what touches.
- **LG-ESCH-5.5** A label with a cross-reference is a flag with its tip on the wire. Others stand on their wires.
- **LG-ESCH-5.6** Busses are drawn with their labels. They connect nothing by themselves, as in EAGLE.

### 6 Drawings

- **LG-ESCH-6.1** Wires with a curve are arcs, in symbols and on sheets. An arc just short of a full turn
  keeps its curve when its circle fits the model, as on a board (LG-EPCB-5.2).
- **LG-ESCH-6.2** Lines, circles, rectangles, polygons and texts keep their widths. What is on a hidden layer is not shown.
- **LG-ESCH-6.3** Text is never upside down or in mirror image. It turns within its box.
- **LG-ESCH-6.4** A placeholder is a text that is nothing but `>` and a name.
- **LG-ESCH-6.5** A frame has its zones, and shows the values of the sheet: `>DRAWING_NAME`, `>SHEET`, `>SHEETS`,
  `>SHEETNR`, `>SHEET_HEADLINE` and the attributes of the schematic.

### 7 Modules

- **LG-ESCH-7.1** Each module instance has sheets of its own, also inside another module.
- **LG-ESCH-7.2** Nets go through ports and have the names that they have on the board.
- **LG-ESCH-7.3** Parts have the path or the offset of their instance. In an instance without an offset that is inside
  one with an offset they have the whole path, and offsets inside offsets add up, so that no two parts have one name. No
  sample of these was at hand. A name without a number at its end has the path too.
- **LG-ESCH-7.4** An instance is a sheet symbol with its ports on its edges, turned like the instance.
- **LG-ESCH-7.5** A module that is missing or contains itself is shown without its sheets.
  So is one beyond the limits, as a single box.

### 8 Variants and libraries

- **LG-ESCH-8.1** The assembly variants are in `Design::variants`, with the parts that they leave out or give another
  value.
- **LG-ESCH-8.2** A library gives one symbol for each device set, with its gates as units, and one more for each other way
  that its packages connect the pins. Packages with the same pads are alternative footprints. A symbol that no device set
  uses stands alone. Texts of a gate after the first one have no place in the model and are told.

### 9 Damaged files

- **LG-ESCH-9.1** Module instances make 2,000 sheets at most, together with those of the schematic.
- **LG-ESCH-9.2** Symbols and modules make 4,000,000 elements at most, counting them each time that they are used.
  The corners of polygons, the zones of frames and the ports of modules count too. Frame rows and columns count
  as drawn, from 1 to 200 each, including values written with a decimal point or exponent.
- **LG-ESCH-9.3** No input panics.

## Diagnostics

| Code | Meaning |
| --- | --- |
| `eagle.sch.implied-power` | Pins are on a net that does not list them, by their name. Information. |
| `eagle.sch.missing-symbol` | A part is not shown, for its library does not have it. |
| `eagle.sch.lost-connection` | A net lists a pin or port that is not on its sheet or that another net has. |
| `eagle.sch.nets-touch` | Nets still touch after moving points aside, a point has no free place around it, or the sheet is too large to tell. |
| `eagle.sch.drawing-left-out` | Dimensions, splines and holes are not shown, in symbols of libraries neither. |
| `eagle.lib.gate-texts` | See LG-ESCH-8.2. Information. |
| `eagle.sch.missing-module`, `eagle.sch.module-in-itself` | See LG-ESCH-7.5. |
| `eagle.sch.too-many-modules`, `eagle.sch.too-large`, `eagle.lib.too-large` | See LG-ESCH-9.1 and LG-ESCH-9.2. |

## Known gaps

- Swap levels of gates and pins, net classes and the results of approved checks have no place in the model.
- Dates such as `>LAST_DATE_TIME` are not in the file, so their places stay empty.
- The variants of parts inside modules are not read.
- Pin numbers and pin names stand where the viewer puts them, not where EAGLE does. Layers keep no colors of their own.
- A label with a cross-reference does not show the sheet and the zone that it leads to.
