"""Run 'python tools/changes.py ../vera20k [--check]' with the engine history available."""

import argparse
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
REVISION = "360910bdcfbc5f98e77a186d6bcede44c7bf4cd8"  # v0.5.2
HISTORY = "src/sim/snapshot/migration/history.rs"


def generate(engine: Path) -> bytes:
    # Compile the engine's actual constants, parent traversal and ordering
    # checks. Only the visibility of two items depends on the engine module tree.
    source = subprocess.check_output(
        ["git", "-C", engine, "show", f"{REVISION}:{HISTORY}"]
    ).decode()
    table = source[source.index("struct Writer {") : source.index("impl Change {")]
    table = table.replace("pub(super) ", "").replace("pub(in crate::sim::snapshot) ", "")
    releases = (ROOT / "src" / "releases.rs").read_text(encoding="utf-8")
    code = table + releases + "\n" + Path(__file__).with_suffix(".rs").read_text(encoding="utf-8")
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / ("changes.exe" if os.name == "nt" else "changes")
        subprocess.run(
            ["rustc", "--edition=2024", "-A", "dead_code", "-o", exe, "-"],
            input=code.encode(),
            check=True,
            cwd=tmp,
        )
        return subprocess.check_output([exe])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engine", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    output = ROOT / "schemas" / "changes.txt"
    data = generate(args.engine)
    if args.check:
        if output.read_text(encoding="utf-8") != data.decode():
            raise SystemExit(f"{output} differs from generated history")
    else:
        output.write_bytes(data)
