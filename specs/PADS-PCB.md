# PADS Layout (`LG-PPCB`)

What the boards (`.asc`, `.pcb`) and decal libraries (`.d`) of PADS Layout become in the model. The code is in `src/pads/layout/`. A reader for each form fills one description of the board in nanometres (`model.rs`), and `build/` makes the model from it.

## LG-PPCB-1 Files

- **1.1** A text board starts with `!PADS-POWERPCB`. A binary board starts with `00 FF`, a version from `2000` to `20FF` (hexadecimal) and a directory of at least 70 tables. The name of the file does not count.
  A UTF-8 byte order mark, spaces and empty lines before a text header do not change its kind, version or units.
  A CP1250, CP1251 or CP1252 header gives the encoding of the board or library, including net names.
  An unknown code page with non-ASCII text gives the warning `pads.pcb.code-page`.
- **1.2** Text boards of version 3 and later are read. The version decides on columns: a line style after the width of a piece since 9.4, and since 9 a line with the font before each text and a corner after the size of a pad. The versions that are years, such as 2005, are older than 9 in this. Versions below 3 give `pads.pcb.version`. Files of versions 5, 9, 9.4, 9.5, 10, 2005 and 2007 were at hand; 3 and 4 follow the manual.
- **1.3** The first line names the unit: `BASIC` (1/38100 mil), `MILS`, `METRIC` or `INCHES`. A decal has its own unit letter, `I` or `M`, except in a file in basic units. A file with another unit is an error.
- **1.4** No bytes stop the reader or make it take memory that the file does not justify. Coordinates end at 3 m. A text file that ends early gives what is there. A binary board cut short before the end of the layer table (69) gives `Error::Damaged` once its directory can be read, even when the first layer name is readable.
- **1.5** A line without a known meaning gives `pads.pcb.unknown-line` with the line.
- **1.6** The name of a section has a star at both ends, and only capitals between them. What a text says is never the name of a section, even when it looks like one.
  After the position and optional font, an empty line or one beginning with `*REMARK*` is the text itself.
  This also holds for attribute labels of parts, decals and jumpers. A remark between records is a comment.

## LG-PPCB-2 Layers

- **2.1** Layers 1 to `MAXIMUMLAYER` are copper from the top down.
- **2.2** A copper layer names the silkscreen, paste, mask and assembly layers that belong to it. Where it does not, the name of a layer says its side (`top`, `bottom`, …), and without a name the usual number does: 21 and 28 mask, 23 and 22 paste, 26 and 29 silkscreen, 27 and 30 assembly (each top, then bottom), 24 drill. A layer of the type `DRILL` is the drill layer under any name. 100 is added when the board can have more than 30 copper layers. All others are `Mechanical`. Level 0 is all layers. The table is `LAYER DATA`, or `LAYER` with the unit of its lengths, such as `LAYER MILS`.
- **2.3** The copper thickness, the material below each copper layer and its dielectric constant make the stackup. Without them the thickness is the usual one, with `pads.pcb.no-thickness`.
- **2.4** A plane of the type `CAM` is a negative. The file does not have its copper: `pads.pcb.plane`.
- **2.5** The type of a plane is not read from a binary board. Inner layers without tracks, drawn copper and filled areas can be such planes, so `pads.pcb.plane-unread` names them because their copper can be missing. An unnamed layer uses the same `Layer N` label as the board.

## LG-PPCB-3 Drawings

- **3.1** `BOARD` lines are put together to outlines and cut-outs. None or open ones give `pads.pcb.no-outline` and `pads.pcb.open-outline`.
- **3.2** An arc is written at the corner where it begins: the start angle and the sweep in tenths of a degree, and the box around the whole circle. A circle is the two ends of a diameter. An arc of 360 degrees is a circle, and so are two half circles that go on around one centre. Half circles with two centres are an S.
- **3.3** `COPPER` is filled copper with its net. A cut-out in it is a hole; one that is in no copper keeps poured copper out.
- **3.4** A keep-out lists what it keeps out: `P` parts, `R` tracks, `C` pours, `V` vias, and `H` heights, `T` test points and `A` accordions, which the model has no place for (`pads.pcb.keepout-kind`).
- **3.5** `UP` and `DOWN` name where the anchor is, so `DOWN` is a text above its anchor. Capital letters are 0.75 of the height in the file, or 0.62 with an outline font.

## LG-PPCB-4 Parts

- **4.1** The decal of a part is what follows `@`, or that of its part type with the number that the part gives. A part without a decal is kept: `pads.pcb.missing-decal`.
- **4.2** A part on the bottom is turned first and then mirrored about its vertical axis.
- **4.3** Lands are `R` round, `S` square, `OF` oval, `RF` rectangle and `A` ring. A corner above zero is round, below zero cut. `O` is taken as round. A long land has a turn, a length and an offset along itself.
- **4.4** A row of a stack is for the mounted side (-2), the inner layers (-1), the far side (0) or one layer. A land of size 0 is no land, and neither are thermal reliefs and clearances (`RT`, `ST`, `RA`, `SA`).
- **4.5** The hole is at the terminal, not in the middle of the land. A slot has a turn, a length and an offset.
- **4.6** Pins have the names of the part type when it has one for each terminal, else those of the decal.
- **4.7** Copper of a decal that names a terminal is part of the copper of that pad. Level 0 is the mounted side, -1 the far side and -2 the inner layers.
- **4.8** Labels show an attribute, its name or both. `Ref.Des.` is the designator. Drawings and the reference on layer 0 or an outer copper layer are silkscreen, other labels there are fabrication. `ORTHO` and `ANGLED` keep a label from being upside down.
- **4.9** The value is the attribute `Value`, or else the part type. `Geometry.Height` is the height. A reused circuit is the property `Reuse`.
- **4.10** Rows on the layers of mask and paste give the size of the opening. A via is covered unless it has such a row. A pin whose copper is drawn in the decal and not in its stack is open on the side of that copper.

## LG-PPCB-5 Nets

- **5.1** `part.pin` words connect pins. `C{1-9}` stands for a run of names. One word stands for 1025 pins at most, and all runs of a file for a million: `pads.pcb.too-many-pins`.
- **5.2** A route is a list of corners. Layer and width are those of the piece that follows. Layer 0 is not routed, and 65 (31 in older files) marks the end. Routes to several pins repeat the pieces that they share, also in another block of the same net; each is kept once.
- **5.3** A corner with `CW` or `CCW` is the centre of an arc between its neighbours.
- **5.4** A via has the land of each layer and the span of its two drill layers. Lands that are not round are drawn round: `pads.pcb.via-shape`.
- **5.5** A jumper between `S` and `E` is a part with two pads.
- **5.6** A test point is on a pin or a via, with 0 for the bottom and 1 for the top.
- **5.7** Net classes are read from the net rules.

## LG-PPCB-6 Pours

- **6.1** `POUROUT` is a zone. `HATOUT` is what was filled in it, which can be several areas. A `CUTOUT` in it is a hole.
- **6.2** All these outlines are the middle of a pen, so a fill is half a pen larger and a `VOIDOUT` half a pen smaller. A `VOIDOUT` is a hole in the fill that it names, in the smallest of its areas that is around the hole.
- **6.3** `PADTHERM` and `VIATHERM` are the spokes to a pad or via.
- **6.4** A pour without a fill gives `pads.pcb.pour-not-filled`. One whose lines leave gaps is drawn solid, with `pads.pcb.hatched-pour`.

## LG-PPCB-7 Libraries

- **7.1** Each decal of `*PADS-LIBRARY-PCB-DECALS` is a footprint, in the order of the names.
- **7.2** The line of a stack has the plating and the hole. The corner of a rectangle comes before its turn.
- **7.3** Labels show the name of their attribute. Line styles and keep-outs are numbers.

## LG-PPCB-8 Binary boards

- **8.1** The directory has the number of records and the bytes of each table. The tables follow in the order 2 to 29, 41, 42, 45 to 48, 49, 51, 50, 52 to 68, 69. Tables 41, 42, 45 to 48, 65 and 66 are written page by page; the end of table 26 lists their pages. A length is 2/3 nm, an angle 1/1800000 degree.
- **8.2** Versions `2017` to `2027` are read, others are an error. Only `2021`, `2022`, `2025`, `2026` and `2027` were seen; the rest give `pads.pcb.version`. If the names of the layers cannot be read at the end, a size before them was wrong, and the file is refused.
- **8.3** These tables are used:

| Table | Content |
| --- | --- |
| 4, 5 | pad stacks; their lands on other layers |
| 8, 9 | texts and labels; their characters |
| 10 to 13 | drawings, pieces, corners, arcs |
| 14 to 16 | decals, terminals, the stack of each terminal |
| 17, 21, 22 | part types, names of pins, parts |
| 23, 24 | nets, connections |
| 25 to 29, 61, 63 | the nodes of the routes, their pages in memory and their layers |
| 49, 60 | the junctions of each net; junctions, which can be vias |
| 52 to 55 | pours, pieces, corners, arcs |
| 62, 64 | tracks, corners |
| 69 | layers |

- **8.4** A track has neither a net nor a layer of its own. The layer follows from the list of nodes of each layer. The net is that of the junctions at its corners, or of the tracks that it touches. A track without either gives `pads.pcb.track-without-net`.
- **8.5** Fills, holes and spokes are chains. The last link is the owner as a number below zero.

These are not read from a binary board (`pads.pcb.binary`): attributes with their values, heights and shown labels, net classes, jumpers, test points, the net of drawn copper (`pads.pcb.copper-net`), planes, line styles, fonts, functions of pins and reused circuits.

These codes were not seen in a sample and follow from the order in which the text form names them: rings (4) and odd lands (5), open copper (3), round cut-outs in copper (6), cuts of the board (8, 9), and texts that end at their anchor (2).

## Limits

- Binary libraries (`.pt9`, `.ld9`) and libraries of part types (`.p`) are not read.
- Design rules, colours and assembly variants are not read. Dimensions are plain lines.
- No board with a jumper was at hand. 5.5 follows the manual alone.

## What was compared

The binary boards LCORE_2, LCORE_4, MAIS_FC and TMS1mmX19 of KiCad's test data have the same parts, pads, tracks, vias, zones, nets and layers as their exports, and the same drawings and texts within 1 nm. MC4_PLUS_CSHAPE lacks 8 labels with attributes. Ems4_Rev2 differs in about 8 of 4507 tracks and 3 of 1104 texts, because the two files were not saved at the same time. On the six of these binary boards that have tracks, no track ends on the copper of another net, and 30 of 19940 track ends are at neither a pad, a via nor another track.
