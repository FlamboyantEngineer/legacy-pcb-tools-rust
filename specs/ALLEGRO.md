# Allegro and OrCAD PCB Editor

The reader opens binary boards (`.brd`) and package symbols (`.dra`) of file releases 16.0 to 19.0. The code is in
`src/orcad/allegro/`. No official description of the format exists. The facts below come from the sources listed at the
end and from comparisons of boards with their text exports.

## The file

All numbers are little-endian words of 32 bits. `g` is 1 from release 17.2 on and `h` is 1 from release 17.4 on: most
blocks grew by a word in these releases.

| Part | Place | Content |
|---|---|---|
| Header | 0 | Release in the first word, role in the third (1 board, 2 package symbol), heads of lists, unit and resolution, layer lists by class |
| Strings | 0x1200 | A number and text up to a zero byte, filled up to a whole word |
| Blocks | after the strings | One after the other, until the file ends or zeros follow |

A block starts with its kind in one byte and three bytes that depend on the kind. Word 1 is its key, by which others
name it, and word 2 the next block of its chain. The last block of a chain names its owner. A block has no length: it
follows from kind and release, so an unknown kind ends the reading. The program version in the header is a history of
edits and not the version of the file.

The reader finds every block in one pass and takes the owner from the block itself. The lists in the header leave out
some items.

| Kind | What it is |
|---|---|
| 0x01, 0x15 to 0x17 | Arc, line |
| 0x03 | Property: code, type and value |
| 0x04, 0x1B | Item with a net, net |
| 0x05, 0x33 | Track, via |
| 0x06, 0x07 | Device, part of the netlist |
| 0x0D, 0x32, 0x29 | Pin of a footprint, pad on the board, pin in a package symbol |
| 0x0E, 0x24, 0x28, 0x34 | Rectangles, shape, void in a shape |
| 0x14 | Lines and arcs of the artwork |
| 0x1C, 0x2F | Padstack, padstack of one pad with changes |
| 0x21, 0x36 | Data blocks and tables: text sizes, layers of the board |
| 0x2A | Names and flags of the subclasses of a class |
| 0x2B, 0x2D | Footprint, its placement |
| 0x2C, 0x37, 0x3C | Named group and its two forms of list |
| 0x30, 0x31 | Text, its characters |
| 0x39, 0x3A | Film and its layers |

## Requirements

### 1. Files

- **LG-ALLEGRO-1.1** Drawings of releases 16.2, 16.6, 17.2, 17.4, 18.1 and 19.0 open with the same content.
- **LG-ALLEGRO-1.2** A drawing from before 16.0 is refused as an unsupported version.
- **LG-ALLEGRO-1.3** When blocks at the end cannot be read, the rest opens with the note `unread-end`.
- **LG-ALLEGRO-1.4** Damaged bytes and cut files never make the reader panic.
- **LG-ALLEGRO-1.5** Items that point at each other in circles end the work after a limit that grows with the size of the
  file, with the note `circular-items`.

### 2. Layers

- **LG-ALLEGRO-2.1** The subclasses of the class ETCH are the copper layers, from the top, with their names.
- **LG-ALLEGRO-2.2** The program has no silkscreen layer. What the silkscreen film prints is on it: the film with the
  fewest layers among those without copper that hold the silkscreen of the packages or the automatic one. The board edge
  and the drawing format in this film are left out. One film can print both sides. Then the subclasses with `BOT` in
  their names are on the bottom, and all others on the top. A film of one side alone goes first.
- **LG-ALLEGRO-2.3** Without such a film, the silkscreen subclasses of packages, board and designators are on it.
- **LG-ALLEGRO-2.4** Assembly, place bound, mask and paste subclasses have layers of the model. Every other class and
  subclass is a mechanical layer with the name `CLASS/SUBCLASS`.
- **LG-ALLEGRO-2.5** The cross-section gives the thickness, material and dielectric values of the layers. The sum is the
  thickness of the board. Before 17.2 it is in data blocks of type 0x518 with texts, from then on in table 0x10.
  The texts are UTF-8 or Windows-1252. A thickness is in metres unless a unit follows, with or without a space.
  Recognised units include mils, inches, centimetres, millimetres and micrometres. A number with an unknown unit
  contributes no thickness.

### 3. Parts

- **LG-ALLEGRO-3.1** A placement has position, angle and side. The program mirrors a part on the bottom from left to
  right and then turns it, so its angle in the model is 180 degrees more.
- **LG-ALLEGRO-3.2** A part has its designator, its value, the name of its footprint, its device type, room, height and
  3D model.
- **LG-ALLEGRO-3.3** A pad has the position of its pin on the board, its number, its name and its net.
- **LG-ALLEGRO-3.4** The padstack gives a pad its copper on each layer, its hole or slot, and its mask and paste openings.
  An opening around a hole without a land keeps its size too.
- **LG-ALLEGRO-3.5** A pad with a changed padstack has the copper of the original one.

### 4. Copper

- **LG-ALLEGRO-4.1** Lines and arcs of tracks have their layer, width and net.
- **LG-ALLEGRO-4.2** A via has its padstack and net. A layer without a land has none in the model.
- **LG-ALLEGRO-4.3** A shape of the class BOUNDARY is a zone. The filled shapes of ETCH that its table names are its
  copper, with their voids. A filled shape without a boundary is a zone with its own copper.
- **LG-ALLEGRO-4.4** On a layer with the flags 0x600, only the lands with a connection exist: those with the end of a
  track of the same net, or in filled copper of the same net.
- **LG-ALLEGRO-4.5** What belongs to the definition of a footprint is not on the board. The placements have copies.
  This includes boundaries.

### 5. Nets

- **LG-ALLEGRO-5.1** Nets have their names, without spaces around them, and the name of their physical constraint set as their class.
- **LG-ALLEGRO-5.2** A group of kind 3 with two nets is a differential pair. The names say which net is the positive one:
  the last character in which they differ is a sign, `N`, `-`, `C` or `M` for the negative and `P`, `+` or `T` for the
  positive net. Where one name has a sign more than the other (`CLK_N` and `CLK`), the net without it is the other one.

### 6. Artwork

- **LG-ALLEGRO-6.1** The board edge is on OUTLINE or DESIGN_OUTLINE of the board geometry, or on the drawing format, and
  the cutouts on CUTOUT, which is never the edge itself. Gaps of up to 0.1 mm are closed where the
  edge does not close otherwise, as where a part draws a piece of it. Without a closed edge the board opens with the
  note `no-outline`.
- **LG-ALLEGRO-6.2** A text has its place, angle, alignment and mirroring, and the size of its text block.
- **LG-ALLEGRO-6.3** Route, via and package keep-out areas are keep-out zones for what their class names.

### 7. Package symbols

- **LG-ALLEGRO-7.1** A package symbol is a footprint with its pads, numbers, artwork and placeholder texts. The sheet
  around the drawing is left out.

## Notes

The codes start with `allegro.pcb.` for a board and with `allegro.lib.` for a package symbol.

| Code | Meaning |
|---|---|
| `unread-end`, `circular-items` | See 1.3 and 1.5 |
| `no-outline`, `open-outline` | The board edge is missing, or some of its lines do not close |
| `pad-without-pin`, `pad-without-padstack`, `via-without-padstack` | The item is left out |
| `pad-shape` | An unknown pad shape is shown as a rectangle |
| `hatched-area` | Hatched copper is shown as solid copper |
| `anti-etch` | A line that cuts into a negative plane is left out |
| `too-many-layers` | More than 255 drawing layers are in use, and some are left out |

## Limits and known gaps

- Releases 16.0, 16.1, 16.4 and those after 19.0 lack a sample. An unknown release number is refused.
- The changes in a padstack of a single pad are not known, so such a pad shows the original padstack.
- A pad with a chamfer has all four corners cut. Which bits stand for which corner is not known.
- Clearances, track widths of constraint sets, design rule errors and unrouted connections are not read.
- Groups of more than two nets and pairs of extended nets are not in the model.
- A negative plane shows its shapes, without the antipads that the program cuts into it.
- A mask opening that differs from the land by more in one direction has the smaller margin on all sides.

## Sources

- Own comparisons with public boards and their text exports.
- The documentation and importer of KiCad (GPL-3.0-or-later) and `brd_parser` (GPL-3.0): facts about the format only. No
  code comes from them.
- [Agni](https://github.com/panyam/agni) (Apache-2.0): the layout of the cross-section, the height property, the names of
  constraint sets, the kind of group for differential pairs, the board edge in a footprint definition, and the direction in
  which parts on the bottom are mirrored.
