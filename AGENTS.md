# Agent instructions

Read [README.md](README.md) and the [specification](specs/README.md) of the format you change. Clone `pcb-viewer-rust`
and, for the lab, `rusty-components` next to this repository, on the branch of the same name or `dev`. Do not edit them
from here.

Before every commit, all of these pass ([CI](.github/workflows/ci.yml) runs them too):

```sh
cargo fmt --all --check
python3 scripts/check-slop.py
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo clippy --locked --workspace --target wasm32-unknown-unknown -- -D warnings
```

- Follow the [code quality rules](https://github.com/FlamboyantEngineer/pcb-viewer-rust/blob/dev/docs/code-quality.md).
  Never weaken a lint or skip a test.
- Several projects that read these formats are under the GPL, KiCad among them. Take facts about a format from them, write
  the facts into the specification and write the code from there. Never copy or follow their code.
- Nothing panics on a file. What is left out becomes a note with a stable code.
- A sample needs a licence that allows it here, a line in the README of its folder and one in
  [THIRD-PARTY.md](THIRD-PARTY.md). Large projects go in [lab/projects.txt](lab/projects.txt) instead.
- A behaviour change updates its specification and its tests, which name the requirement. After a change to a reader, open
  the projects of that format in the lab and look at them.
