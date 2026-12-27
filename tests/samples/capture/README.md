# Capture samples

| File | Source | License |
| --- | --- | --- |
| `0000.OLB` to `0007.OLB` | [OpenOrCadParser](https://github.com/Werni2A/OpenOrCadParser), `test/test_cases` | MIT, Copyright (c) 2021 Dominik Wernberger |
| `avalon-parts.OLB` | [Avalon](https://github.com/GeorgeHahn/Avalon), `hardware/PARTS.OLB` | Public domain: its `LICENSE` says so for the hardware design |
| `power-unit.OLB` | [OpenCellular](https://github.com/Telecominfraproject/OpenCellular), `electronics/power-unit/Rev-A/schematics/POWER.OLB` | CC BY 4.0, `LICENSE-HARDWARE` |
| `breakout-power.DSN` | OpenCellular, `electronics/breakout/schematic/dsn/OC_CONNECT_1_BRKOUT_BRD.DSN` | CC BY 4.0, `LICENSE-HARDWARE` |
| `breakout-power.nets` | OpenCellular, `electronics/breakout/schematic/Netlist/pstxnet.dat` | CC BY 4.0, `LICENSE-HARDWARE` |

Two files are changed. `breakout-power.DSN` lacks the pages `BOARD CONNECTOR` and `TEST CONNECTORS`; the other streams
are as they were. `breakout-power.nets` has one line for each net: its name, then those of its pins that are on the
page `POWER AND RESET SWITCH`.
