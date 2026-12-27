#!/usr/bin/env python3
"""Builds the web page of the lab, with the files of the projects beside it.

    python3 lab/build-web.py OUT

OUT has to lie outside the repository. Needs the wasm32-unknown-unknown target and wasm-bindgen-cli at the version that
Cargo.lock has. Any web server can show OUT, such as `python3 -m http.server -d OUT`."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

LAB = Path(__file__).resolve().parent
ROOT = LAB.parent
TRIPLE = "wasm32-unknown-unknown"


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = Path(sys.argv[1]).resolve()
    if out.is_relative_to(ROOT):
        sys.exit("OUT has to lie outside the repository")
    lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    wanted = re.search(r'name = "wasm-bindgen"\nversion = "([^"]+)"', lock)[1]
    bindgen = shutil.which("wasm-bindgen")
    found = subprocess.check_output([bindgen, "--version"], text=True).split()[1] if bindgen else "none"
    if found != wanted:
        sys.exit(f"wasm-bindgen {wanted} is needed, found {found}: "
                 f"cargo install wasm-bindgen-cli --locked --version {wanted}")
    build = ["cargo", "build", "--locked", "-p", "legacy-pcb-lab", "--profile", "web", "--target", TRIPLE]
    subprocess.run(build, cwd=ROOT, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    program = target / TRIPLE / "web" / "legacy-pcb-lab.wasm"
    out.mkdir(parents=True, exist_ok=True)
    subprocess.run([bindgen, program, "--target", "web", "--no-typescript", "--remove-name-section",
                    "--out-dir", out, "--out-name", "legacy_pcb_lab"], check=True)
    shutil.copyfile(LAB / "web" / "index.html", out / "index.html")
    subprocess.run([sys.executable, LAB / "fetch.py", out / "samples"], check=True)


if __name__ == "__main__":
    main()
