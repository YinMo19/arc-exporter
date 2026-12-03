"""Collect the license and notice files shipped by the crates in this native build."""
import json
from pathlib import Path
import subprocess
import sys


def metadata():
    host = next(
        line.removeprefix("host: ")
        for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
        if line.startswith("host: ")
    )
    return json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", host,
    ]))


def notice_files(crate, root):
    files = {
        path for path in root.iterdir()
        if path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE"))
    }
    if crate["name"] == "rquickjs-sys":
        files.add(root / "quickjs/LICENSE")
    if crate["name"] == "lua-src":
        files.update(root.glob("lua-5.2*/lua.h"))
    if crate["license_file"]:
        files.add(root / crate["license_file"])
    for path in sorted(files):
        if path.is_dir():
            yield from sorted(p for p in path.rglob("*") if p.is_file())
        else:
            yield path


def main(destination):
    index = []
    notices = {}
    for crate in sorted(metadata()["packages"], key=lambda c: (c["name"], c["version"])):
        if not crate["source"]:
            continue
        root = Path(crate["manifest_path"]).parent
        name = f"{crate['name']} {crate['version']}"
        index.append(f"{name}: {crate['license'] or crate['license_file']}")
        for path in notice_files(crate, root):
            text = path.read_bytes()
            if path.name == "lua.h":
                text = text[text.rindex(b"* Copyright (C)"):].split(b"***", 1)[0]
                text = b"\n".join(line.removeprefix(b"* ") for line in text.splitlines())
            text = b"\n".join(line.rstrip() for line in text.splitlines()).rstrip() + b"\n"
            notices.setdefault(text, []).append(f"{name} ({path.relative_to(root)})")

    with destination.open("wb") as out:
        out.write(("\n".join(index) + "\n").encode())
        for text, sources in notices.items():
            out.write(("\n" + "=" * 72 + "\n" + "\n".join(sources) + "\n\n").encode())
            out.write(text)
            out.write(b"\n")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
