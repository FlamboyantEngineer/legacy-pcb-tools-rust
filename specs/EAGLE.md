# EAGLE files (`LG-EAGLE`)

How a board, a schematic or a library of EAGLE becomes a tree of elements. [EAGLE-PCB.md](EAGLE-PCB.md) says what the tree of a board or a package becomes in the model. The code is in `src/eagle/mod.rs`, `tree.rs` and `binary/`.

EAGLE has two containers. Version 6 and later write XML after a public document type, `eagle.dtd`. Versions 3 to 5 write a binary stream. The binary reader makes the elements that the XML of the same drawing has, so that everything behind it knows one format only.

## LG-EAGLE-1 Files

- **1.1** An XML file becomes a tree of elements with their attributes and texts. A document type is allowed and not fetched.
- **1.2** The kind of a file follows from its content, whatever its name is: `<board>`, `<schematic>` or `<library>` in XML, and the record 0x1B, 0x14 or 0x15 after the layers of a binary file.
  As in EDA Format Converter, the XML kind is the child of the drawing in the EAGLE document. Comments, descriptions,
  names that only start the same and embedded libraries do not name the kind. Another root is another format.
- **1.3** The design has the generator `EAGLE` and the version that the file names.
- **1.4** A file without a board, schematic or library in its drawing, or whose XML does not parse, is an `Error::Damaged`. A binary file of another version than 3 to 5 is an `Error::UnsupportedVersion`.
- **1.5** Damaged bytes never panic. Elements deeper than 32 levels and records deeper than 12 are left out.

## LG-EAGLE-2 Binary: the stream

A file is a list of records of 24 bytes, a list of long texts, and blocks with rules and net classes. Numbers are little-endian.

- **2.1** The first byte of a record says what it is. The first record is 0x10: the number of all records is at 4 (4 bytes), the version at 8 and 9.
- **2.2** The stream is a tree in pre-order. A record that holds others counts all records of each group, including those deeper inside.

| Record | Holds | Counts (offset, bytes), in the order of the stream |
| --- | --- | --- |
| 0x14 schematic | attributes, libraries, sheets | 12/4, 4/4, 8/4. Version 4 has no attributes and another number at 12 |
| 0x15 library | device sets, symbols, packages | 4/4, 8/4, 12/4 |
| 0x17, 0x18, 0x19 | the three lists of a library | 4/4 |
| 0x1A sheet | drawings, parts, buses, nets | 2/2, 12/4, 16/4, 20/4 |
| 0x1B board | libraries, drawings, elements, signals | 12/4, 2/2, 16/4, 20/4 |
| 0x37 device set | devices, gates | 4/2, 2/2 |
| signal, symbol, package, net, segment, polygon, element, instance, device, part, bus | their items | 2/2 |

- **2.3** A text fits its field or is in the list of long texts. A field that starts with 0x7F takes the next one of the list. In a record with two texts the one at the end takes its text first.
- **2.4** A length is in tenths of a micrometre in 4 bytes. Widths, drills, sizes and distances are half of the value in 2 bytes.
- **2.5** The angle has 12 bits for a full turn. 0x1000 is mirrored, and 0x4000 is spin.
- **2.6** The last byte of a wire says how it is bent: 0 straight, 0x78 to 0x7B a quarter and 0x7C to 0x7F half of a circle. 0x81 is any arc: its coordinates have 3 bytes each and their signs in byte 19, and bytes 7, 11 and 15 are one coordinate of the centre, X where the chord is steep and Y where it is flat. The bits of byte 22 are the style (1, 2), flat ends (0x10) and counter-clockwise (0x20).
- **2.7** References are numbers from 1: an element names its library and package, a contact its element and pad, a pin its part, gate and pin. The tree has the names. Names that a list has twice get a number, those of libraries in a schematic too.
- **2.8** Records whose code is not known are left out, with what they hold.

## LG-EAGLE-3 Binary: items

- **3.1** Pads, SMDs, vias, holes, texts, circles, rectangles, polygons, frames, junctions, labels and pins have the attributes of the XML. A value that a missing attribute stands for is left out, as EAGLE does.
- **3.2** The layers that a via connects are the halves of byte 16, counted from 0.
- **3.3** A device connects its gates to its package with a number for each pad. The device set says how many of the low bits are the pin; the rest is the gate. Numbers have one byte or two.
- **3.4** The technologies of a device follow each other, the last letter of each with its highest bit set. With attributes, 0x01 is before each attribute name, 0x04 before each technology and 0x02 before each of its values.
  These names and values are texts as in 4.1.
- **3.5** A part without a value of its own has none, although the file stores the name of its device, which is made as LG-ESCH-2.4 says.
- **3.6** The texts of a smashed part are elements `attribute` with a place. One at the origin of its part is not shown.
- **3.7** An attribute of the drawing or of a part is one text, `NAME!value`.

## LG-EAGLE-4 Binary: blocks

After the records are blocks: a tag of 2 bytes, 2 bytes, the length in 4 bytes, the content and a checksum of 4 bytes, which is not checked.

- **4.1** 13 12 is the list of long texts, each with a zero at its end. Texts are UTF-8 or Windows-1252.
- **4.2** 10 04 has the design rules: name, description and layer setup as texts, then the mark 78 56 34 12 and the values in the order of the XML. They become `designrules` with the names of the XML.
- **4.3** 25 04 is a net class: name, number, width, drill and clearances.
- **4.4** Other blocks are skipped. 12 10 has approved errors; 23 05 is not known.

## How it was checked

29 files of public repositories exist as binary and as XML in their history. The trees were compared line by line. In boards and schematics that nobody changed in between, all items are equal but for the parameters of the autorouter and the mark `smashed` on parts that have no texts; the largest library has 39 724 equal elements and 33 others, which are later edits. In all 89 binary files at hand, of versions 4 and 5, every tree ends where the file says, and every long text finds its place.

## Known gaps

- No file of version 3 was at hand. The place of pad names in it follows from the description of the format alone.
- No binary schematic with several sheets that share buses was at hand.
- The bits for the borders of a frame, and the rule for hidden attributes in 3.6, are inferred from few files.
- The parameters of the autorouter and approved errors are left out.
