# Lab

Opens open source projects, and any other file the library reads, in the board, 3D, schematic and library views of
[pcb-viewer-rust](https://github.com/FlamboyantEngineer/pcb-viewer-rust). A click on a net or a part shows it in every
view. It needs `pcb-viewer-rust` and `rusty-components` beside this repository.

```sh
python3 lab/fetch.py                                    # gets the projects, 66 MB
cargo run --release -p legacy-pcb-lab                   # opens the first project
cargo run --release -p legacy-pcb-lab project=pyportal view=schematic
cargo run --release -p legacy-pcb-lab board.brd sheet.dsn
```

`view=` takes `3d`, `schematic` or `library`. Open or drop a board together with its schematic to pick nets in both.

## In a browser

```sh
rustup target add wasm32-unknown-unknown
python3 lab/build-web.py ../legacy-pcb-lab-web
python3 -m http.server -d ../legacy-pcb-lab-web
```

The build script names the version of `wasm-bindgen-cli` it needs. The page takes the same words:
`?project=parallella&view=3d`. Files you open stay on your computer.

## The projects

[projects.txt](projects.txt) lists every project with its licence, commit, files and their SHA-256. The files are not in
this repository. The page serves them unchanged, with a link to each project.
