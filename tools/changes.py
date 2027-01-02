"""Run 'python tools/changes.py ../vera20k [--check]' with the engine history available."""

import argparse
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
REVISION = "47d10a14c04746fc26b6b0786b43d6d20e329e82"  # v0.5.5
MIGRATION = "src/sim/snapshot/migration"


def generate(engine: Path) -> bytes:
    def read(path: str) -> str:
        return subprocess.check_output(
            ["git", "-C", engine, "show", f"{REVISION}:{path}"]
        ).decode()

    # The history uses Kratos and Phobos defaults defined in its parent module.
    parent = read(f"{MIGRATION}.rs")
    start = parent.index("pub(super) const KRATOS_AE_STATE_DEFAULT")
    defaults = parent[start : parent.index("const MIGRATION_ENVELOPE_VERSION")]
    source = read(f"{MIGRATION}/history.rs")
    table = defaults + source[source.index("struct Writer {") : source.index("impl Change {")]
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
