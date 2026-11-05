#!/usr/bin/env python3
"""Measure the Rust tree, including untracked work, using rustfmt item boundaries."""
import argparse
from collections import Counter, deque
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib


# Internal dependencies point down. Import tools are a separate branch, so
# runtime packages may not depend on them even when their rank would allow it.
LAYERS = [
    "asset-schema-derive resonance-formats plmpeg",
    "symphonia-constants",
    "symphonia-script",
    "symphonia-script-compiler resonance-script-content resonance-audio",
    "resonance-content",
    "resonance-battle resonance-events resonance-media resonance-importer",
    "resonance-game",
    "resonance-presentation",
    "resonance resonance-script resonance-oracle",
]
TOOLS = {
    "resonance-importer", "resonance-script", "resonance-oracle",
}


def workspace():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--offline", "--locked", "--format-version", "1", "--no-deps"]
    )
    return json.loads(metadata)["packages"]


def check_dependencies(packages):
    ranks = {name: rank for rank, layer in enumerate(LAYERS) for name in layer.split()}
    for name in sorted(ranks.keys() ^ {p["name"] for p in packages}):
        yield f"Update architecture layers for {name}"
    for package in packages:
        owner = package["name"]
        for dep in package["dependencies"]:
            target = dep["name"]
            if dep["kind"] == "dev" or target not in ranks or owner not in ranks:
                continue
            if ranks[owner] <= ranks[target] or (target in TOOLS and owner not in TOOLS):
                yield f"Unexpected dependency {owner} -> {target}"


def sources():
    output = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.rs"]
    )
    checked = set()
    for name in sorted(os.fsdecode(output).split("\0")):
        if not name:
            continue
        path = Path(name)
        for part in [*reversed(path.parents), path]:
            if part not in checked:
                if part.is_symlink():
                    sys.exit(f"Refusing symbolic link {part}")
                checked.add(part)
        if path.is_file():
            yield path, path.read_text(encoding="utf-8").splitlines()


def revision_sources(commit):
    """Compare the same files at a commit without checking out another tree."""
    tree = subprocess.check_output(["git", "ls-tree", "-rz", commit])
    with subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as blobs:
        for item in tree.split(b"\0"):
            if not item.endswith(b".rs"):
                continue
            info, path = item.split(b"\t", 1)
            mode, _, content = info.split()
            if mode not in (b"100644", b"100755"):
                sys.exit(f"Non-regular source at {commit} in {os.fsdecode(path)}")
            blobs.stdin.write(content + b"\n")
            blobs.stdin.flush()
            size = int(blobs.stdout.readline().split()[-1])
            data = blobs.stdout.read(size)
            if blobs.stdout.read(1) != b"\n":
                sys.exit(f"Truncated git output at {os.fsdecode(path)}")
            yield Path(os.fsdecode(path)), data.decode("utf-8").splitlines()


VIS = r" *(?:pub(?:\([^)]*\))? +)?"
FUNCTION = re.compile(VIS + r'(?:(?:async|unsafe|const|extern "C") +)*fn (\w+)')
MODULE = re.compile(VIS + r"mod (\w+);")
TEST = re.compile(r' *#!?\[(?:test\]|cfg\((?:(?:all|any)\()?(?:test\b|feature = "test-support"))')
TEST_PATH = re.compile(r"(^|/)(?:test(?:s|ing|_support|_utils)?|\w+_tests?|fixtures?|\w+_fixture)(/|\.rs$)")


def end(lines, start):
    """Exclusive end of an item. Closers of nested blocks are further indented."""
    indent = len(lines[start]) - len(lines[start].lstrip())
    close = " " * indent + "}"
    opened = False
    for i in range(start, len(lines)):
        line = lines[i]
        if line.startswith(close):
            return i + 1
        if not opened:
            if line.endswith(";") or ("{" in line and line.endswith("}")):
                return i + 1
            opened = "{" in line
    return start + 1


def test_ranges(path, lines, modules):
    """Follow test-only modules, including #[path] and their child directories."""
    flags = bytearray(len(lines))
    for i, line in enumerate(lines):
        if flags[i] or not TEST.match(line):
            continue
        j = i + 1
        while j < len(lines) and lines[j].lstrip().startswith(("#[", "//")):
            j += 1
        if j == len(lines):
            break
        if module := MODULE.match(lines[j]):
            explicit = re.search(r'#\[path = "([^"]+)"\]', "\n".join(lines[i:j]))
            if explicit:
                stem = Path(os.path.normpath(path.parent / explicit[1])).with_suffix("")
            else:
                parent = path.parent if path.stem in ("lib", "main", "mod") else path.with_suffix("")
                stem = parent / module[1]
            modules.add(stem)
        stop = len(lines) if line.startswith("#!") else end(lines, j)
        flags[i:stop] = b"\1" * (stop - i)
    return flags


def measure(files, details):
    modules = set()
    rows = [(path, lines, test_ranges(path, lines, modules)) for path, lines in files]
    sizes = Counter()
    long_files, functions = [], []
    seen, repeats, locations = {}, Counter(), {}
    for path, lines, flags in rows:
        stem = path.with_suffix("")
        if TEST_PATH.search(path.as_posix()) or stem in modules or modules.intersection(stem.parents):
            flags = b"\1" * len(lines)
        group = "/".join(path.parts[:2])
        sizes[group, "prod"] += len(lines) - sum(flags)
        sizes[group, "test"] += sum(flags)
        if len(lines) > 1000:
            long_files.append((len(lines), path))
        window = deque(maxlen=10)
        for i, line in enumerate(lines):
            if not flags[i] and (fn := FUNCTION.match(line)):
                length = end(lines, i) - i
                if length > 150:
                    functions.append((length, f"{path}:{i + 1} {fn[1]}"))
            code = line.strip()
            if len(code) < 4 or code.startswith(("//", "#[", "use ", "pub use ")):
                continue
            window.append((code, i + 1))
            if len(window) == window.maxlen:
                key = tuple(text for text, _ in window)
                here = (path, window[0][1])
                first = seen.setdefault(key, here)
                if first != here:
                    pair = (first[0], path)
                    repeats[pair] += 1
                    locations.setdefault(pair, (first[1], here[1]))
    if details:
        print("Production    Tests    Directory")
        for group in sorted({group for group, _ in sizes}):
            print(f"{sizes[group, 'prod']:10,} {sizes[group, 'test']:8,}    {group}")
        for size, name in sorted(long_files, reverse=True):
            print(f"{size:6} lines    {name}")
        for length, name in sorted(functions, reverse=True):
            print(f"{length:6} lines    {name}")
        for pair, count in repeats.most_common(20):
            lines = locations[pair]
            print(f"{count:6} repeated windows    {pair[0]}:{lines[0]}    {pair[1]}:{lines[1]}")
    production = sum(n for (_, kind), n in sizes.items() if kind == "prod")
    tests = sum(sizes.values()) - production
    violations = [f"{name} exceeds 500 lines ({size})" for size, name in functions if size > 500]
    return {
        "Production Rust lines": production,
        "Testing Rust lines": tests,
        "Total Rust lines": production + tests,
        "Rust files": len(rows),
        "Files over 1,000 lines": len(long_files),
        "Production functions over 150": len(functions),
        "Production functions over 500": len(violations),
        "Repeated ten-line windows": repeats.total(),
    }, violations


def package_counts(lock, members=None):
    packages = tomllib.loads(lock)["package"]
    if members is None:
        # All local paths in this workspace's lockfile are workspace members.
        members = sum("source" not in p for p in packages)
    return {"Workspace packages": members, "Locked packages": len(packages)}


def report(current, base):
    previous = {}
    if base:
        commit = subprocess.check_output(
            ["git", "rev-parse", "--verify", "--end-of-options", base + "^{commit}"], text=True
        ).strip()
        previous, _ = measure(revision_sources(commit), False)
        lock = subprocess.check_output(["git", "show", commit + ":Cargo.lock"], text=True)
        previous.update(package_counts(lock))
    targets = {"Production Rust lines": 320000, "Testing Rust lines": 150000,
               "Production functions over 500": 0}
    left = f"{base:>12} {'Change':>10} " if previous else ""
    print(f"{'Metric':32} {left}{'Current':>12} {'Target':>10}")
    for name, count in current.items():
        delta = f"{previous[name]:12,} {count - previous[name]:+10,} " if previous else ""
        target = f"{targets[name]:10,}" if name in targets else ""
        print(f"{name:32} {delta}{count:12,} {target}".rstrip())


if __name__ == "__main__":
    os.chdir(Path(__file__).absolute().parents[1])
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--details", action="store_true", help="show directories and review locations")
    parser.add_argument("--base", help="also report sizes at a Git revision, e.g. HEAD")
    args = parser.parse_args()
    packages = workspace()
    current, errors = measure(sources(), args.details)
    lock = Path("Cargo.lock")
    if lock.is_symlink():
        sys.exit(f"Refusing symbolic link {lock}")
    current.update(package_counts(lock.read_text(encoding="utf-8"), len(packages)))
    report(current, args.base)
    errors.extend(check_dependencies(packages))
    for error in errors:
        print(error, file=sys.stderr)
    sys.exit(bool(errors))
