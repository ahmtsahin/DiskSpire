#!/usr/bin/env python3
"""Verify release notices offline or rebuild from checksum-verified Cargo archives.

Run cargo fetch --locked once, then use Python 3.11+ with --write or --verify.
The lightweight --check needs only Python 3.9+ and the source checkout.
"""
import argparse
import hashlib
import io
import os
from pathlib import Path, PurePosixPath
import re
import tarfile

ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / "Cargo.lock"
OUTPUT = ROOT / "THIRD_PARTY_NOTICES.txt"
SCRIPTS = ROOT / "scripts"
TITLE = "DiskSpire third-party notices"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"

# These projects published crates without their repository-level MIT documents.
# Keep the originals in the tree so regeneration needs no GitHub connection.
SUPPLEMENTS = {
    "objc2-MIT.txt": (
        "madsmtm/objc2/blob/5237cbf081d04ef75a1f6a207b4018e7c1ae7438/LICENSE.txt",
        "e353f37b12aefbb9f9b29490e837cfee05d9bda70804b3562839a3285c1df1e5"),
    "objc2-encode.txt": (
        "madsmtm/objc2/blob/8d214f5477365ffcbcbb7de058c86ed9a518efb7/LICENSE.md",
        "7f976f7e9cb2d87df7230606feb932c3f21ac0e664045a775b600046ff850c54"),
    "malloc_buf-MIT.txt": (
        "SSheldon/malloc_buf/blob/d9a3e539642bd90e07df458d226b19cdfa606863/LICENSE",
        "aced7b57e474a63edb5a724954222bf7659c01ceef0e648a03af799582991db7"),
}


def digest(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def inputs():
    # Text mode normalizes CRLF in Git for Windows checkouts.
    docs = {}
    for name, (_, expected) in SUPPLEMENTS.items():
        text = (SCRIPTS / "licenses" / name).read_text(encoding="utf-8")
        if digest(text) != expected:
            raise SystemExit(f"Unexpected license text in scripts/licenses/{name}")
        docs[name] = text
    lock = LOCK.read_text(encoding="utf-8")
    generator = Path(__file__).read_text(encoding="utf-8")
    return lock, docs, digest(lock + "\0" + generator)


def archive(package, cache):
    name = f"{package['name']}-{package['version']}.crate"
    for path in sorted(cache.glob(f"*/{name}")):
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() == package["checksum"]:
            return data
    raise SystemExit(f"No checksum-matching {name} in the Cargo cache. Run cargo fetch --locked.")


def notice_file(path):
    if "licenses" in (part.lower() for part in path.parts[:-1]):
        return True
    return bool(re.fullmatch(
        r"(?:licen[cs]e|unlicense|copying|copyright|notices?|authors)(?:[-._].*)?",
        path.name, re.I)) and path.suffix != ".rs"


def crate(package, cache, tomllib):
    """Read only text from the locked archive, without extracting anything."""
    data = archive(package, cache)
    name = package["name"]
    docs = {}
    manifest = None
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as stream:
        for item in stream:
            if not item.isfile():
                continue
            path = PurePosixPath(item.name).relative_to(f"{name}-{package['version']}")
            if str(path) == "Cargo.toml":
                manifest = tomllib.load(stream.extractfile(item))["package"]
            elif notice_file(path):
                docs[str(path)] = stream.extractfile(item).read().decode("utf-8-sig")
            elif path.suffix == ".xml" and (name.startswith("wayland-") or name == "khronos_api"):
                # Copyright blocks accompanying generated bindings.
                xml = stream.extractfile(item).read().decode("utf-8")
                match = re.search(r"<(copyright|comment)>(.*?)</\1>", xml, re.S)
                if match and "copyright" in match[2].lower():
                    docs[str(path)] = match[2].strip().removeprefix("<![CDATA[").removesuffix("]]>")
            elif name in ("gl_generator", "khronos_api") and (path.name == "lib.rs" or path.suffix == ".idl"):
                text = stream.extractfile(item).read().decode("utf-8")
                header = re.match(r"(?://[^\n]*\n)+", text)
                if header and "Copyright" in header[0]:
                    docs[str(path)] = header[0]
    if not manifest or manifest["name"] != name or manifest["version"] != package["version"]:
        raise SystemExit(f"Mismatched Cargo.toml for {name}")
    return manifest, docs


def choose(manifest, docs, supplements, common):
    """Only handle reviewed SPDX alternatives. Fail on unfamiliar obligations."""
    name = manifest["name"]
    declared = manifest.get("license", "")
    if manifest.get("repository") == "https://github.com/madsmtm/objc2":
        docs["objc2-MIT.txt"] = supplements["objc2-MIT.txt"]
        if name == "objc2-encode":
            docs["objc2-encode.txt"] = supplements["objc2-encode.txt"]
    elif name == "malloc_buf":
        docs["malloc_buf-MIT.txt"] = supplements["malloc_buf-MIT.txt"]
    elif name in ("block", "dispatch") and manifest.get("authors") == ["Steven Sheldon"]:
        # Neither archive supplies a notice. The author and MIT terms match
        # the author's objc2 text. Do not invent a copyright date.
        docs["MIT (Steven Sheldon)"] = supplements["objc2-MIT.txt"]

    terms = " ".join(text.lower() for key, text in docs.items() if "/" not in key)
    has_mit = "permission is hereby granted" in terms and "the software" in terms
    if declared == "Apache-2.0 AND MIT" and has_mit:
        docs["Apache-2.0"] = common["Apache-2.0"]
        return declared
    if declared == "(MIT OR Apache-2.0) AND Unicode-3.0" and has_mit and "unicode license v3" in terms:
        return "MIT AND Unicode-3.0"
    if declared == "CC0-1.0":
        docs["CC0-1.0"] = common["CC0-1.0"]
        return declared
    if declared in ("BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib") and len(terms) > 500:
        return declared
    alternatives = declared.replace("/", " OR ").split(" OR ")
    if "MIT" in alternatives and has_mit and name != "android-activity":
        return "MIT"
    if "Apache-2.0" in alternatives:
        # A few crate archives omit the shared workspace file or only ship a
        # relative path to it. Keep the upstream notice and supply full terms.
        if "end of terms and conditions" not in terms:
            docs["Apache-2.0"] = common["Apache-2.0"]
        return "Apache-2.0"
    raise SystemExit(f"Review license and notices for {name} ({declared})")


def sections(text):
    """Keep distinct copyright appendices without repeating the full terms."""
    text = "\n".join(line.rstrip(" \t") for line in text.split("\n")).strip("\n")
    if text in ("../LICENSE.MIT", "../LICENSE.APACHE"):
        return  # wgpu-hal points outside its crate. choose() supplied the text.
    if text.lstrip().startswith("Apache License"):
        terms, end, appendix = text.partition("END OF TERMS AND CONDITIONS")
        if end and appendix.strip():
            yield terms + end
            yield appendix.strip("\n")
            return
    yield text


def render(lock, supplements):
    try:
        import tomllib
    except ImportError:
        raise SystemExit("Regenerating third-party notices requires Python 3.11+") from None
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry" / "cache"
    packages = {}
    for item in tomllib.loads(lock)["package"]:
        if item["name"] == "DiskSpire" and "source" not in item:
            continue
        if item.get("source") != REGISTRY or "checksum" not in item:
            raise SystemExit(f"Review non-registry package {item['name']}")
        packages[item["name"], item["version"]] = crate(item, cache, tomllib)

    # Copies of standard texts already included in the verified archives.
    common = {}
    for (name, _), (_, docs) in packages.items():
        if name == "sevenz-rust2":
            common["Apache-2.0"] = docs["LICENSE"]
        if name == "wayland-protocols-plasma":
            common["CC0-1.0"] = docs["plasma-wayland-protocols/LICENSES/CC0-1.0.txt"]
    if ("END OF TERMS AND CONDITIONS" not in common.get("Apache-2.0", "")
            or "CC0 1.0 Universal" not in common.get("CC0-1.0", "")):
        raise SystemExit("Review the shared Apache-2.0 and CC0-1.0 texts")

    lines = [
        f"Cargo.lock covers {len(packages)} external packages, including build tools",
        "and dependencies for other platforms. Each binary uses a subset.",
        "DiskSpire's own MIT license is in LICENSE.",
        "",
        "The index gives each archive's declared license, the option used here",
        "and references to the original texts below. Cargo's older / means OR.",
        "Additional notices for bundled components and alternative licenses are",
        "retained for reference. Texts differing only in spacing appear once.",
        "Shared Apache terms and project-specific appendices have separate IDs.",
        "",
        "Sources: https://crates.io/crates/<name>/<version> (see Cargo.lock for SHA-256).",
        "Shared Apache-2.0 text from sevenz-rust2, CC0-1.0 from the Plasma protocols.",
        "block and dispatch declare MIT and credit Steven Sheldon without a license",
        "file. Their entries reference the same author's MIT terms from objc2.",
        "Supplemental upstream texts omitted from the published crates:",
    ]
    for file, (url, _) in SUPPLEMENTS.items():
        lines.append(f"  {file}  https://github.com/{url}")
    lines += ["", "Package | Declared | Selected | Texts"]
    texts = {}
    for key in sorted(packages):
        manifest, docs = packages[key]
        selected = choose(manifest, docs, supplements, common)
        refs = []
        for file in sorted(docs):
            for text in sections(docs[file].replace("\r\n", "\n")):
                body = " ".join(text.split())
                if not body:
                    raise SystemExit(f"Empty notice for {key[0]} in {file}")
                ref, _ = texts.setdefault(body, (f"[{len(texts)+1:03}]", text))
                if ref not in refs:
                    refs.append(ref)
        lines.append(f"{key[0]} {key[1]} | {manifest['license']} | {selected} | {' '.join(refs)}")
    lines.extend(["", f"License and notice texts ({len(texts)})"])
    for ref, text in texts.values():
        lines.extend(["", f"{ref} " + "-" * 66, text])
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="check inputs and output offline")
    mode.add_argument("--verify", action="store_true", help="compare against locked Cargo archives")
    mode.add_argument("--write", action="store_true", help="regenerate from locked Cargo archives")
    args = parser.parse_args()
    lock, supplements, inputs_hash = inputs()
    if args.check or args.verify:
        if not OUTPUT.is_file():
            raise SystemExit(f"Missing {OUTPUT.name}")
        current = OUTPUT.read_text(encoding="utf-8")
    if args.check:
        body = current.partition("\n\n")[2]
    else:
        body = render(lock, supplements)
    expected = (f"{TITLE}\nInputs SHA-256: {inputs_hash}\n"
                f"Contents SHA-256: {digest(body)}\n\n{body}")
    if args.write:
        OUTPUT.write_bytes(expected.encode("utf-8"))
    elif not body or current != expected:
        raise SystemExit(f"Stale {OUTPUT.name}. Run cargo fetch --locked and python scripts/notices.py --write")
    print(f"{OUTPUT.name}: {body.splitlines()[0].split(',')[0]}")


if __name__ == "__main__":
    main()
