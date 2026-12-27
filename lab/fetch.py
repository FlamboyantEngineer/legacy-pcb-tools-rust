#!/usr/bin/env python3
"""Gets the files of the open source projects in projects.txt from GitHub into a folder.

    python3 lab/fetch.py [FOLDER]        default: lab/samples

A file that is there already is only checked. The files keep the licenses of their projects."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
from pathlib import Path
import sys
from urllib.parse import quote
from urllib.request import urlopen

LAB = Path(__file__).resolve().parent


def files(text):
    """The address, the local path and the checksum of every file."""
    for line in text.splitlines():
        kind, *words = [word.strip() for word in line.split("|")]
        if kind == "project":
            _, _, _, repository, commit = words
        elif kind == "file":
            path, checksum = words
            address = f"https://raw.githubusercontent.com/{repository}/{commit}/{quote(path)}"
            yield address, f"{repository}/{path}", checksum


def fetch(folder, address, path, checksum):
    """Gets one file and says how that went. A file with other content is an error."""
    target = folder / path
    if target.is_file() and hashlib.sha256(target.read_bytes()).hexdigest() == checksum:
        return f"have {path}"
    with urlopen(address, timeout=60) as answer:
        content = answer.read()
    if hashlib.sha256(content).hexdigest() != checksum:
        raise ValueError(f"{address} is not the file that projects.txt names")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(content)
    return f"got {path}"


def main():
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else LAB / "samples"
    wanted = list(files((LAB / "projects.txt").read_text(encoding="utf-8")))
    with ThreadPoolExecutor(4) as pool:
        for line in pool.map(lambda file: fetch(folder, *file), wanted):
            print(line)


if __name__ == "__main__":
    main()
