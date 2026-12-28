# Third-party material

The source code of the library is under the licences in [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
This file lists what comes from others.

## Format facts

No code of these projects is in the library. The specifications say which facts come from where.

| Source | Licence | Used for |
| --- | --- | --- |
| [OpenOrCadParser](https://github.com/Werni2A/OpenOrCadParser) | MIT, notice below | Record layouts of Capture files |
| [Agni](https://github.com/panyam/agni) | Apache-2.0 | Record layouts of Capture files; cross-section, heights, names of constraint sets, pair table, outline and mirroring in Allegro files |
| [KiCad](https://gitlab.com/kicad/code/kicad) | GPL-3.0-or-later | Facts about all six formats, described in own words in the specifications |
| [brd_parser](https://github.com/bernayigit/brd_parser) | GPL-3.0 | Facts about Allegro files |
| [Konium Designer](https://github.com/knivd/Konium-Designer) | GPL-3.0-or-later | Capture bus ranges, EAGLE via extents and PADS text headers |
| [EDA Format Converter](https://github.com/Abdulhamid-Baghdadi/eda-format-converter) | MIT | EAGLE drawing kinds, libraries and pads |
| PADS format manuals of the vendor | | Text formats of PADS Layout and PADS Logic |

The notice of OpenOrCadParser:

> MIT License
>
> Copyright (c) 2021 Dominik Wernberger
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

## Samples

They are test data under their own licences, are not compiled into the library and are described in the README of their
folder.

| Files | Origin | Licence |
| --- | --- | --- |
| `tests/samples/capture/0000.OLB` to `0007.OLB` | OpenOrCadParser | MIT, notice above |
| `tests/samples/capture/avalon-parts.OLB` | [Avalon](https://github.com/GeorgeHahn/Avalon) | Public domain |
| `tests/samples/capture/power-unit.OLB`, `breakout-power.DSN`, `breakout-power.nets` | [OpenCellular](https://github.com/Telecominfraproject/OpenCellular), the last two shortened | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| `tests/samples/eagle/open-log.brd` | [OpenLog](https://github.com/sparkfun/OpenLog), SparkFun Electronics | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |
| `tests/samples/eagle/minty-perma-proto.sch` | [Perma-Proto](https://github.com/adafruit/Adafruit-Perma-Proto-PCB), Adafruit Industries | [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/), with the text in its [README](tests/samples/eagle/README.md) |
| `tests/samples/pads-layout/arcs.pcb`, `arcs.asc` | [easyeda_to_pads](https://github.com/Jiangshan00001/easyeda_to_pads) | Apache-2.0 |
| `docs/images/*.webp` | Pictures of open source designs | [Listed there](docs/images/README.md) |

The lab fetches further projects, which are not in this repository: [lab/projects.txt](lab/projects.txt).

## Dependencies

Cargo fetches them. The library has two: `ecad-model` (pcb-viewer-rust, MIT OR Apache-2.0) and `roxmltree` (MIT OR
Apache-2.0). The lab adds `eframe` and `rfd` for its window, and the viewer and widget crates of this family.
