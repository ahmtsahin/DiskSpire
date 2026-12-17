"""Exercise path parsing and first-scan totals with a disposable open file."""
import csv
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def check(exe):
    with tempfile.TemporaryDirectory(prefix="diskspire-report-") as work:
        root = Path(work)
        source = root / "input = data"
        source.mkdir()
        env = dict(os.environ, LOCALAPPDATA=str(root / "profile"),
                   XDG_DATA_HOME=str(root / "profile"), HOME=str(root))
        with (source / "download.part").open("wb", buffering=0) as writer:
            for index, flags in enumerate([
                ["--path", str(source)], [f"--path={source}"],
                ["--path"], ["--path="], ["--path", "--names"],
                ["--path", str(source), f"--path={source}"],
            ]):
                dest = root / f"result {index}"
                dest.mkdir()
                if index < 2:
                    # No other measurement between the write and the report.
                    # On NTFS, enumerating the parent can return the old size.
                    writer.write(b"X" * 1_000_000)
                result = subprocess.run(
                    [exe, "--report=csv", f"--output={dest}", *flags],
                    cwd=work, env=env, capture_output=True, timeout=30,
                )
                files = list(dest.glob("*.csv"))
                if index >= 2:
                    if result.returncode == 0 or files:
                        raise RuntimeError(f"Invalid arguments produced a report: {flags}")
                    continue
                if result.returncode or len(files) != 1:
                    raise RuntimeError(f"Report failed: {result.stderr!r}")
                with files[0].open(encoding="utf-8-sig", newline="") as stream:
                    row = next(csv.DictReader(stream))
                if (row["section"], row["item"], int(row["bytes"]), int(row["files"])) != (
                    "summary", "scan", (index + 1) * 1_000_000, 1
                ):
                    raise RuntimeError(f"Unexpected report summary: {row}")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
    print("Report sources and open-writer totals verified.")

