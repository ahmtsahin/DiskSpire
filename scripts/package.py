#!/usr/bin/env python3
"""Package a local release build. Uses only Python's standard library."""
import argparse
import hashlib
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
RELEASE_DOCS = ("README.md", "KILAVUZ.md")
DOCS = (*RELEASE_DOCS, "GUIDE.md")
LEGAL = ("LICENSE", "THIRD_PARTY_NOTICES.txt")
LINUX = "linux-x86_64.tar.gz"
WINDOWS = "windows-x64.zip"
MAC = "macOS-universal.zip"
SOURCE = "source.zip"


def version():
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    package = manifest.partition("[package]")[2].split("\n[", 1)[0]
    match = re.search(r'^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"\s*$', package, re.M)
    if not match:
        raise SystemExit("Expected a numeric major.minor.patch in Cargo.toml")
    return match[1]


def repository(value):
    """Derive the owner and repository without assuming an account name."""
    origin = value or os.environ.get("GITHUB_REPOSITORY")
    if not origin:
        try:
            origin = subprocess.check_output(
                ["git", "remote", "get-url", "origin"], cwd=ROOT, text=True,
                stderr=subprocess.DEVNULL
            ).strip()
        except (OSError, subprocess.CalledProcessError):
            raise SystemExit("Set the GitHub origin or run python scripts/package.py links OWNER/REPO") from None
    match = re.fullmatch(
        r"(?:(?:https://github\.com/|git@github\.com:|ssh://git@github\.com/))?"
        r"([a-zA-Z0-9-]+/[a-zA-Z0-9_][a-zA-Z0-9_.-]*?)(?:\.git)?/?", origin
    )
    if not match:
        raise SystemExit("Provide the GitHub repository as OWNER/REPO")
    return match[1]


def set_links(value):
    # This explicit command is the only one that changes checked-in docs.
    url = f"https://github.com/{repository(value)}/releases"
    updates = {}
    for doc in RELEASE_DOCS:
        path = ROOT / doc
        text = path.read_bytes().decode("utf-8")
        updated, count = re.subn(
            r"(?m)^(\*\*\[[^\]\r\n]+\]\()[^)]+(\)\*\* <!-- latest-release -->)",
            lambda m: m[1] + url + m[2], text
        )
        if count != 1:
            raise SystemExit(f"Expected one latest-release link in {doc}")
        updates[path] = updated.encode("utf-8")
    for path, data in updates.items():
        if path.read_bytes() != data:
            path.write_bytes(data)
    print(url)


def checked(path):
    if not path.is_file() or path.is_symlink() or path.stat().st_size == 0:
        raise SystemExit(f"Missing, linked or empty file: {path.name}")
    return path


def check_inputs():
    current = version()
    for doc in DOCS:
        body = checked(ROOT / doc).read_text(encoding="utf-8")
        for found in re.findall(r"(?:DiskSpire[- ]|\bv)(\d+\.\d+\.\d+)", body):
            if found != current:
                raise SystemExit(f"Outdated DiskSpire version in {doc}: {found}, expected {current}")
    subprocess.run([sys.executable, str(ROOT / "scripts/notices.py"), "--check"],
                   cwd=ROOT, check=True)


def source_files():
    # Only public source inputs. Never recurse into dist, target, private
    # clips, user profiles, hidden directories or arbitrary checkout files.
    for name in (".gitattributes", ".gitignore", "Cargo.toml", "Cargo.lock",
                 "build.rs", *LEGAL, *DOCS):
        yield checked(ROOT / name)
    for folder, extensions in {
        "src": {".rs", ".wgsl"}, "locales": {".txt"},
        "demo": {".tsv", ".md", ".py"}, "media": {".jpg", ".gif", ".png"},
        "scripts": {".sh", ".py", ".ps1"}, "scripts/licenses": {".txt"},
        "packaging": {".plist", ".swift", ".md"},
        ".github/workflows": {".yaml", ".yml"},
    }.items():
        base = ROOT / folder
        for path in sorted(base.rglob("*")):
            if path.suffix not in extensions or not path.is_file():
                continue
            if any(part.startswith(".") for part in path.relative_to(base).parts):
                continue
            if path.resolve() != path:
                raise SystemExit(f"Refusing a linked source input: {path.name}")
            yield checked(path)


def offline_docs():
    # The source archive includes the original GIF, scripts and CI files.
    # Binary archives keep the full guides but omit source-only links.
    files = {name: checked(ROOT / name).read_bytes() for name in LEGAL}
    for image in sorted((ROOT / "media").glob("*.jpg")):
        files["media/" + image.name] = checked(image).read_bytes()
    for doc in DOCS:
        body = checked(ROOT / doc).read_text(encoding="utf-8")
        body = re.sub(r"<!-- source-only -->.*?<!-- /source-only -->\n?", "", body, flags=re.S)
        body = re.sub(r"\[([^\]\n]+)\]\((?:demo|scripts|\.github)/[^)]+\)", r"\1", body)
        files[doc] = body.encode("utf-8")
    for doc in DOCS:
        for link in re.findall(r"\]\(([^)]+)\)", files[doc].decode("utf-8")):
            if not link.startswith(("https://", "#")) and link.split("#")[0] not in files:
                raise SystemExit(f"Unresolved package link in {doc}: {link}")
    return files


def package(kind, dest):
    check_inputs()
    stem = f"DiskSpire-{version()}"
    if kind != SOURCE:
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release"
        name = "DiskSpire.exe" if kind == WINDOWS else "DiskSpire"
        binary = checked(target / name)
        if kind == LINUX:
            with binary.open("rb") as f:
                header = f.read(20)
            if header[:6] != b"\x7fELF\x02\x01":
                raise SystemExit("Expected a 64-bit little-endian Linux binary")
            architecture = {62: "x86_64", 183: "aarch64"}.get(int.from_bytes(header[18:20], "little"))
            if not architecture:
                raise SystemExit("Expected an x86_64 or aarch64 Linux binary")
            kind = f"linux-{architecture}.tar.gz"
    dest.mkdir(parents=True, exist_ok=True)
    archive = dest / f"{stem}-{kind}"
    with tempfile.TemporaryDirectory(prefix=".diskspire-", dir=dest) as tmp:
        staged = Path(tmp) / archive.name
        if kind == SOURCE:
            with zipfile.ZipFile(staged, "w", zipfile.ZIP_DEFLATED) as z:
                for path in source_files():
                    z.write(path, f"{stem}/{path.relative_to(ROOT).as_posix()}")
        else:
            files = offline_docs()
            if kind == WINDOWS:
                with zipfile.ZipFile(staged, "w", zipfile.ZIP_DEFLATED) as z:
                    z.write(binary, name)
                    for entry, content in files.items():
                        z.writestr(entry, content)
            else:
                # Set permissions explicitly even when running from a Windows mount.
                with tarfile.open(staged, "w:gz") as tar:
                    for entry, data in [(name, binary.read_bytes()), *files.items()]:
                        info = tarfile.TarInfo(f"{stem}-linux-{architecture}/{entry}")
                        info.size = len(data)
                        info.mode = 0o755 if entry == name else 0o644
                        tar.addfile(info, io.BytesIO(data))
        staged.replace(archive)
    print(archive.name)


def check_archive(path, kind):
    """Reject stale docs and missing licenses before producing a release manifest."""
    stem = f"DiskSpire-{version()}"
    if kind == MAC:
        expected = {"DiskSpire.app/Contents/Resources/" + n: checked(ROOT/n).read_bytes()
                    for n in LEGAL}
    elif kind == SOURCE:
        expected = {stem + "/" + p.relative_to(ROOT).as_posix(): p.read_bytes()
                    for p in source_files()}
    else:
        prefix = stem + "-linux-x86_64/" if kind == LINUX else ""
        expected = {prefix + n: data for n, data in offline_docs().items()}

    def compare(name, data):
        baseline = expected[name]
        if not name.endswith((".jpg", ".gif", ".png")):
            data = data.replace(b"\r\n", b"\n")
            baseline = baseline.replace(b"\r\n", b"\n")
        if data != baseline:
            raise SystemExit(f"{path.name}: stale or different {name}")

    if kind == LINUX:
        with tarfile.open(path, "r:gz") as archive:
            for name in expected:
                entry = archive.getmember(name)
                if not entry.isfile():
                    raise SystemExit(f"Expected regular file: {name}")
                compare(name, archive.extractfile(entry).read())
    else:
        with zipfile.ZipFile(path) as archive:
            if kind == SOURCE and sorted(archive.namelist()) != sorted(expected):
                raise SystemExit(f"{path.name}: source files do not match the release inputs")
            for name in expected:
                compare(name, archive.read(name))


def checksums(directory, require_mac):
    check_inputs()
    prefix = f"DiskSpire-{version()}-"
    names = [LINUX, WINDOWS, SOURCE]
    if require_mac or (directory / (prefix + MAC)).exists():
        names.append(MAC)
    rows = []
    for suffix in names:
        path = checked(directory / (prefix + suffix))
        check_archive(path, suffix)
        digest = hashlib.sha256()
        with path.open("rb") as f:
            for block in iter(lambda: f.read(1024 * 1024), b""):
                digest.update(block)
        rows.append(f"{digest.hexdigest()}  {path.name}\n")
    output = directory / (prefix + "SHA256SUMS.txt")
    if output.is_symlink():
        raise SystemExit("Refusing to overwrite a checksum symlink")
    output.write_bytes("".join(rows).encode("ascii"))
    print(output.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    for cmd in ("windows", "linux", "source", "version"):
        commands.add_parser(cmd)
    checks = commands.add_parser("checksums")
    checks.add_argument("--directory", type=Path, default=DIST)
    checks.add_argument("--require-mac", action="store_true")
    commands.add_parser("links").add_argument("repository", nargs="?")
    args = parser.parse_args()
    if args.action == "version":
        print(version())
    elif args.action == "links":
        set_links(args.repository)
    elif args.action == "checksums":
        checksums(args.directory, args.require_mac)
    else:
        package({"windows": WINDOWS, "linux": LINUX, "source": SOURCE}[args.action], DIST)


if __name__ == "__main__":
    main()
