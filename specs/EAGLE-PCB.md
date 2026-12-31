# EAGLE boards and footprints (`LG-EPCB`)

What the elements of a `.brd` file and the packages of a `.lbr` file become in the model. The code is in `src/eagle/board/`. The tree comes from [EAGLE.md](EAGLE.md).

## LG-EPCB-1 Units and frames

- **1.1** Coordinates are in millimetres, Y up. Rules name a unit: `mil`, `mic`, `inch` or `mm`. Lengths read from the file are kept inside 10 m, and a value that is no number counts as missing.

## LG-EPCB-2 Layers

- **2.1** The rule `layerSetup` lists the copper layers, such as `(1*16)` or `(1+2*15+16)`; numbers next to a square bracket are depths of blind vias. A layer that a signal has copper on counts too. The first is `Copper(0)`, the last the bottom, and the others are inner layers in between.
  The ends of a blind or buried via count too when no layer setup is given, even when neither has a wire or pour.
  Konium Designer also reads the two numbers of a via extent as evidence for the copper layers.
- **2.2** The other layers are:

| EAGLE | Model |
| --- | --- |
| 19 Unrouted | left out: the model finds missing connections itself |
| 20 Dimension | board outline |
| 21, 22 Place and 25, 26 Names | silkscreen |
| 27, 28 Values and 51, 52 Docu | fabrication |
| 29, 30 Stop | solder mask openings |
| 31, 32 Cream | paste |
| 35, 36 Glue | adhesive |
| 39, 40 Keepout | courtyard |
| 41, 42 Restrict | keep-out for tracks and pours on that copper side |
| 43 vRestrict | keep-out for vias on all copper |
| 44 Drills | drill |
| all others, also those of the user | `Mechanical` with the number |

- **2.3** The layer list has the copper and every other layer that is used, with the names in the file.
- **2.4** `mtCopper` and `mtIsolate` give the stack-up and, added up, the thickness. A `*` between two layers is a core and a `+` a prepreg. Without them the thickness is 1.6 mm.

## LG-EPCB-3 Parts

- **3.1** An element places a package of its library. The library is found by its name and, for managed ones, its address (`urn`).
  A reference without an address prefers the local package, even when a managed library with that name came first.
- **3.2** `rot` is `S` for spin, `M` for mirrored and the angle. A mirrored part is turned first and mirrored left to right after that. It is on the bottom, and its rotation in the model is 180° less the angle.
- **3.3** The layers of a mirrored part change sides. Copper layer n becomes 17 − n.
- **3.4** The attributes are properties, beside the description of the package without its HTML, the name and address of the 3D package and the address of the library. A 3D package has no file, so there is no model.
- **3.5** The variants of the design have the parts that they leave out and the values that they change. `populate="no"` on an element marks the part itself.
- **3.6** The packages of all parts draw 1,000,000 elements at most, counting them for each part. The parts after that are there without pads and drawings, with a note.

## LG-EPCB-4 Pads and vias

- **4.1** The ring around a hole is a share of the drill inside limits, by the rules for pads and vias, outside and inside. The diameter in the file counts when it is larger.
- **4.2** A pad is square, round, octagonal, long or has an offset. `psTop`, `psBottom` and `psFirst` change the shape on a side or that of the first pad. On inner layers pads are round.
- **4.3** Long pads and those with an offset are longer than wide by a percentage in the rules. The hole of the latter is off the middle.
- **4.4** An SMD has rounded corners by its roundness or by the rules, whichever is more.
- **4.5** Solder mask openings are larger than the pad and stencil openings smaller, by a share of the shorter side inside limits. `stop="no"` and `cream="no"` close them.
- **4.6** A via up to the drill `mlViaStopLimit` is covered by the mask, unless it has `alwaysstop`. A via has the copper layers of its extent.
  An explicit extent must give two distinct layer numbers in 1 to 16 and reach at least two active layers.
  A damaged extent does not stand for a through via. Only an absent extent defaults to through.
- **4.7** A free hole is not plated.

## LG-EPCB-5 Drawings

- **5.1** Wires on copper are tracks. On other layers they are lines with their dashes.
- **5.2** `curve` is the angle of an arc, positive for counter-clockwise. Below 0.01° it is a line.
  The computed centre and radius of a shallow arc may exceed 10 m so that wires and polygon sides reach their endpoints.
  An angle so close to a full turn that the circle cannot fit in the model gives a straight line.
- **5.3** A circle without a width is a disc. A rectangle turns about its middle. A polygon is filled, with a line of its width around it.
  Two vertices suffice only when at least one side is an arc.
- **5.4** An area on a restrict layer is a keep-out zone.
- **5.5** A dimension is drawn: lines, arrows and the measured length in its unit. A package can have dimensions too.

## LG-EPCB-6 Texts

- **6.1** Placeholders such as `>NAME` and `>VALUE` show the values of the part, then the attributes of the part, those of the drawing, and `>DRAWING_NAME` the name of the file. One without a value is left out with a note.
  Attribute references ignore ASCII letter case. The drawing name excludes the folders and file extension.
- **6.2** A smashed part has its texts where its attributes say, in the way that `display` says. Texts of its package that show something of the drawing stay where they are.
- **6.3** A text that would be upside down is turned half around, about its own middle, unless it has spin. For the bottom this counts as seen from below.
- **6.4** The vector font is drawn with lines, whose width is `ratio` percent of the size. The size includes that width. The other two fonts are Arial and Courier New.

## LG-EPCB-7 Signals

- **7.1** A signal is a net with its class. Its contacts give the net to all pads of that name. A signal without a name gets a free `N$` name.
- **7.2** A polygon of a signal is a zone with its isolation as clearance, its width as least width, thermals and orphans. Rank 1 is filled first. A `cutout` is a keep-out for pours.
- **7.3** EAGLE does not save the copper of pours. They have an outline and no fill, with a note.

## LG-EPCB-8 Outline

- **8.1** The lines on layer 20, of the board and of its parts, are joined to outlines and cut-outs. What does not close, and a board without an outline, give a warning.
- **8.2** Straight lines of 0.4 mm or more on layer 20 that are no part of a closed outline are slots of that width.
  A closed outline of wide lines is the edge, unless leaving out all wide lines closes more of the others and keeps the size of the board, as where a slot begins at the edge.

## LG-EPCB-9 Footprints

- **9.1** Every package of a library is a board with one part, `REF**`, whose value is the name of the package. Pads follow the rules that EAGLE starts with, since a library has none.

## Notes

The codes start with `eagle.pcb.` for a board and `eagle.lib.` for a library.

| Code | Severity | Meaning |
| --- | --- | --- |
| `pours-without-copper` | info | 7.3 |
| `hatched-area` | info | A hatched area is shown solid |
| `via-shape` | info | A square or octagonal via is shown round |
| `text-without-value` | info | 6.1 |
| `dimension` | info | An angle dimension was left out |
| `unknown-element` | info | An element that is not known was left out |
| `outline-open`, `outline-missing` | warning | 8.1 |
| `layer-missing` | warning | A drawing is on a copper layer that the board does not have |
| `polygon-without-area` | warning | A polygon has too few corners |
| `too-large` | warning | 3.6 |
| `package-missing`, `pad-missing` | warning | A reference leads nowhere |
| `via-without-layers` | warning | A via has an invalid extent or reaches fewer than two copper layers |

## How it was checked

The 498 pads of `SparkFun-GPS.lbr` are where the footprints that KiCad made of it have them, with the same size, drill and angle. On 14 public boards with bottom parts that are turned by 90° or 270°, tracks end at the middle of most of their pads. If those parts were mirrored first and turned after that, almost none would. Pictures were compared with a photo of one board.

## Known gaps

- Copper that a package draws has no net, also when it touches a pad.
- Flat ends of wires are shown round, and thermals of single pads are not kept.
- The rules for micro vias are not used, nor is the option that inner pads keep the diameter of the library.
- Radius and diameter dimensions follow the description of the format; no sample was at hand.
- Milling (46) is a drawing and cuts nothing.
