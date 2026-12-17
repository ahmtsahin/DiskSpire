"""Reproduce the sample using already-downloaded npm registry tarballs."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import time


DIRECT = {
    "next": "16.3.0", "react": "19.3.1", "react-dom": "19.3.1",
    "lucide-react": "1.81.0", "three": "0.186.1", "date-fns": "2.30.0",
    "framer-motion": "12.43.0", "typescript": "5.9.3", "zod": "3.25.76",
    "zustand": "5.0.14", "tailwindcss": "4.3.0", "clsx": "2.1.1",
}
INDIRECT = {
    "@next/env": "16.3.0", "@next/swc-win32-x64-msvc": "16.3.0",
    "@swc/helpers": "0.5.15", "baseline-browser-mapping": "2.11.35",
    "caniuse-lite": "1.0.30001820", "postcss": "8.5.23", "styled-jsx": "5.1.6",
    "sharp": "0.35.3", "@img/sharp-win32-x64": "0.35.3", "@img/colour": "1.1.0",
    "detect-libc": "2.1.2", "semver": "7.8.6", "scheduler": "0.28.0",
    "tslib": "2.9.1", "client-only": "0.0.1", "@babel/runtime": "7.29.10",
    "nanoid": "3.3.20", "picocolors": "1.1.1", "source-map-js": "1.3.0",
    "motion-dom": "12.43.0", "motion-utils": "12.39.0",
}


def prepare(folder, source):
    packages = folder.parent / "packages"
    packages.mkdir()
    project = {"name": "diskspire-npm-check", "version": "1.0.0",
               "private": True, "dependencies": DIRECT}
    lock = {"name": project["name"], "version": project["version"],
            "lockfileVersion": 3, "requires": True, "packages": {"": project}}
    for name, version in (DIRECT | INDIRECT).items():
        file = f"{name.split('/')[-1]}-{version}.tgz"
        archive = packages / file
        shutil.copyfile(source / file, archive)
        with tarfile.open(archive, "r:gz") as payload:
            data = json.load(payload.extractfile("package/package.json"))
        if (data["name"], data["version"]) != (name, version):
            raise ValueError(f"Unexpected package in {file}")
        digest = hashlib.sha512(archive.read_bytes()).digest()
        lock["packages"]["node_modules/" + name] = {
            "version": version, "resolved": "file:../packages/" + file,
            "integrity": "sha512-" + base64.b64encode(digest).decode(),
            **{k: data[k] for k in ("dependencies", "bin") if k in data},
            "optionalDependencies": {k: v for k, v in data.get("optionalDependencies", {}).items() if k in INDIRECT},
        }
    for path, obj in (("package.json", project), ("package-lock.json", lock)):
        (folder / path).write_bytes((json.dumps(obj, indent=2) + "\n").encode())


def measure(root):
    sizes, files = {}, 0
    with os.scandir(root) as children:
        for item in children:
            if item.is_file(follow_symlinks=False):
                sizes[item.name] = item.stat(follow_symlinks=False).st_size
                files += 1
                continue
            if not item.is_dir(follow_symlinks=False):
                continue
            stack, size = [item.path], 0
            while stack:
                with os.scandir(stack.pop()) as entries:
                    for entry in entries:
                        if entry.is_dir(follow_symlinks=False):
                            stack.append(entry.path)
                        elif entry.is_file(follow_symlinks=False):
                            files += 1
                            size += entry.stat(follow_symlinks=False).st_size
            sizes[item.name] = size
    return files, sizes


def record(folder):
    modules = folder / "node_modules"
    modules.mkdir()
    rows = [(0, 0, {})]
    npm = shutil.which("npm.cmd" if os.name == "nt" else "npm")
    if not npm:
        raise RuntimeError("npm must be available on PATH")
    start = time.monotonic()
    with subprocess.Popen([npm, "install", "--offline", "--ignore-scripts",
                           "--no-audit", "--no-fund", "--no-update-notifier",
                           "--cache", "../install-cache"], cwd=folder) as child:
        while True:
            status = child.poll()
            if status:
                raise RuntimeError(f"npm exited with status {status}")
            try:
                current = measure(modules)
            except FileNotFoundError:
                if status is not None:
                    raise
            else:
                if current != rows[-1][1:]:
                    rows.append((round((time.monotonic() - start) * 1000), *current))
            if status is not None:
                break
            time.sleep(0.20)
    if len(rows) < 3 or rows[-1][1] == 0:
        raise RuntimeError("Too few measurements for a replay")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tarballs", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.exists():
        parser.error("Choose a new output file")
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work) / "project"
        folder.mkdir()
        prepare(folder, args.tarballs)
        rows = record(folder)
    names = sorted(set().union(*(row[2] for row in rows)))
    with args.output.open("x", encoding="utf-8", newline="") as out:
        print("ms", "files", *names, file=out, sep="\t")
        for ms, count, sizes in rows:
            print(ms, count, *(sizes.get(n, "-") for n in names), file=out, sep="\t")
    print(len(rows), "samples,", rows[-1][1], "files,", sum(rows[-1][2].values()), "bytes")


if __name__ == "__main__":
    main()
