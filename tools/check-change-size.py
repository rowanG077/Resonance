#!/usr/bin/env python3
"""Gate raw-LF growth against frozen main; --json emits the complete audit ledger."""
import argparse
import collections
import functools
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

BASE = "37ac9ebd6110290cd46b1945a1e015aa4920b181"
LIMIT = 20_000
ROOT = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip())

CONSTANTS = "crates/symphonia-constants/"
IMPORTER_LIMITS = {
    "crates/importer/src/": {"files": 130, "raw_lf": 37_991, "bytes": 1_401_243},
    "apps/resonance-import/src/": {"files": 1, "raw_lf": 290, "bytes": 9_901},
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def leaves(node):
    if node["type"] == "Token":
        if node["kind"] != "WHITESPACE":
            yield node
    else:
        for child in node["children"]:
            yield from leaves(child)


# rust-analyzer parses normal Rust items and supplies physical source spans.
# ids! has a narrow data grammar of its own. Accept numeric IDs, enum aliases
# and literal or inherited resource names; expressions outside it stay charged.
IDENT = r"[A-Za-z_]\w*"
INTEGER = r"[iu](?:8|16|32|64|128|size)"
ALIAS = rf"{IDENT} : : {IDENT}"
ENUM_HEADER = re.compile(rf"ids ! \{{ pub enum {IDENT} : {INTEGER} \{{ \}} \}}")
MEMBER = re.compile(
    rf"{IDENT} = (?:-? ?@int|{ALIAS} as {INTEGER})"
    rf"(?: = > (?:@str|CharacterId : : {IDENT} \. resource_name \( \) \. unwrap \( \)))? ?[,]?"
)
DATA_NODES = {
    "ENUM", "VARIANT_LIST", "VARIANT", "CONST", "CONST_ARG", "NAME", "VISIBILITY", "DOC_COMMENT",
    "REF_TYPE", "ARRAY_TYPE", "SLICE_TYPE", "TUPLE_TYPE", "PATH_TYPE", "LIFETIME",
    "REF_EXPR", "ARRAY_EXPR", "TUPLE_EXPR", "PAREN_EXPR", "PREFIX_EXPR",
    "PATH_EXPR", "PATH", "PATH_SEGMENT", "NAME_REF", "LITERAL",
}
COMMENTS = {"COMMENT", "INNER_DOC_COMMENT"}


def signature(tokens):
    kinds = {"INT_NUMBER": "@int", "STRING": "@str"}
    return " ".join(kinds.get(t["kind"], t["text"]) for t in tokens
                    if t["kind"] not in COMMENTS | {"OUTER_DOC_COMMENT"})


def id_tokens(item):
    tree = item["children"][-1]
    if tree["kind"] != "TOKEN_TREE":
        return
    groups = [c for c in tree["children"] if c["kind"] == "TOKEN_TREE"]
    if not groups:
        return
    body = groups[-1]
    body_tokens = list(leaves(body))
    start, end = body_tokens[0]["start"][0], body_tokens[-1]["end"][0]
    header = [t for t in leaves(item) if t["end"][0] <= start or t["start"][0] >= end]
    # Serde naming attributes are support code, separate from the enum itself.
    attr = '# [ cfg_attr ( feature = @str , serde ( rename_all = @str ) ) ]'
    header.extend([body_tokens[0], body_tokens[-1]])
    header.sort(key=lambda t: t["start"][0])
    if not ENUM_HEADER.fullmatch(signature(header).replace(attr + " ", "")):
        return
    found = False
    members = []
    for node in body["children"][1:-1]:
        members.extend(leaves(node))
        if node["kind"] == "COMMA":
            if MEMBER.fullmatch(signature(members)):
                found = True
                yield from members
            members = []
    if MEMBER.fullmatch(signature(members)):
        found = True
        yield from members
    if not found:
        return
    attrs = [(c["start"][0], c["end"][0]) for c in groups[:-1]]
    yield from (t for t in header if t["kind"] != "POUND" and
                not any(a <= t["start"][0] < b for a, b in attrs))


def literal(node):
    return node["type"] == "Token" or (
        node["kind"] in DATA_NODES and all(literal(c) for c in node["children"])
    )


@functools.lru_cache(maxsize=128)
def constant_ranges(data):
    tree = json.loads(subprocess.check_output(["rust-analyzer", "parse", "--json"], input=data))
    require(tree["kind"] == "SOURCE_FILE" and tree["end"][0] == len(data), "incomplete Rust parse")
    credited = set()
    # Only top-level data items in the actual constants modules qualify.
    # In particular, never descend into test, trait, impl, fn or macro bodies.
    if not any(c["kind"] == "ATTR" for c in tree["children"]):
        for item in tree["children"]:
            children = item.get("children", [])
            if any(c["kind"] == "ATTR" for c in children):
                continue
            if item["kind"] == "MACRO_CALL":
                tokens = id_tokens(item)
            elif literal(item) and (item["kind"] == "ENUM" or
                  (item["kind"] == "CONST" and any(c["kind"] == "EQ" for c in children))):
                tokens = leaves(item)
            else:
                continue
            credited.update(t["start"][0] for t in tokens if t["kind"] not in COMMENTS)
    eligible, supporting = set(), set()
    for t in leaves(tree):
        if t["end"][0] > t["start"][0]:
            rows = eligible if t["start"][0] in credited else supporting
            rows.update(range(t["start"][1] + 1, t["end"][1] + 1 + (t["end"][2] > 0)))
    # A raw LF belongs to a definition only when its line has eligible tokens
    # and no supporting code/prose. Unoccupied lines and the unterminated tail
    # are never subtracted.
    line_count = data.count(b"\n")
    numbers = sorted(n for n in eligible - supporting if n <= line_count)
    ranges = []
    for n in numbers:
        if ranges and ranges[-1][1] == n - 1:
            ranges[-1][1] = n
        else:
            ranges.append([n, n])
    return ranges


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args])

def stamp(path):
    for parent in [ROOT, *path.relative_to(ROOT).parents][:-1]:
        require(not (ROOT / parent).is_symlink(), f"symbolic link: {parent}")
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode), f"non-regular file: {path}")
    return info.st_size, info.st_mtime_ns, info.st_ctime_ns, info.st_ino

def current():
    names = git("ls-files", "-z", "--cached", "--others", "--exclude-standard").split(b"\0")
    return sorted({os.fsdecode(p) for p in names if p and os.path.lexists(ROOT / os.fsdecode(p))})


def test_path(path):
    parts, stem = Path(path).parts, Path(path).stem
    return "tests" in parts or stem in {"tests", "test_support", "test_fixture"} or stem.startswith("test_") or stem.endswith(("_test", "_tests"))


def describe(path, data):
    try:
        data.decode("utf-8")
        text = b"\0" not in data
    except UnicodeDecodeError:
        text = False
    require(text or not path.endswith(".rs"), f"non-text Rust source: {path}")
    ranges = constant_ranges(data) if path.startswith(CONSTANTS + "src/") and path.endswith(".rs") and not test_path(path) else []
    return {"text": text, "rust": text and path.endswith(".rs"), "bytes": len(data),
            "lines": data.count(b"\n") if text else 0,
            "eligible_constants_lf": sum(end - start + 1 for start, end in ranges),
            "eligible_ranges": ranges,
            "test_named_path": test_path(path),
            "sha256": hashlib.sha256(data).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    entries = [r.split(b"\t", 1) for r in git("ls-tree", "-rz", BASE).split(b"\0") if r]
    baseline = {}
    batch = subprocess.Popen(["git", "-C", str(ROOT), "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    for header, rawpath in entries:
        mode, kind, oid = header.split()
        require(mode in (b"100644", b"100755") and kind == b"blob", f"non-regular baseline: {rawpath!r}")
        batch.stdin.write(oid + b"\n"); batch.stdin.flush()
        size = int(batch.stdout.readline().split()[2])
        baseline[os.fsdecode(rawpath)] = batch.stdout.read(size)
        require(batch.stdout.read(1) == b"\n", "invalid git batch record")
    batch.stdin.close(); require(batch.wait() == 0, "could not read baseline blobs")
    names, snapshots, worktree = current(), {}, {}
    for path in names:
        snapshots[path] = stamp(ROOT / path)
        worktree[path] = (ROOT / path).read_bytes()
        require(stamp(ROOT / path) == snapshots[path], f"changed while reading: {path}")
    sides = {"baseline": {p: describe(p, b) for p, b in baseline.items()},
             "current": {p: describe(p, b) for p, b in worktree.items()}}
    totals = {}
    for label, predicate in [("all_text", lambda x: x["text"]), ("rust", lambda x: x["rust"])]:
        rows = {side: {"files": sum(predicate(x) for x in files.values()),
                      "raw_lf": sum(x["lines"] for x in files.values() if predicate(x)),
                      "eligible_constants_lf": sum(x["eligible_constants_lf"] for x in files.values() if predicate(x))}
                for side, files in sides.items()}
        for row in rows.values(): row["outside_constants"] = row["raw_lf"] - row["eligible_constants_lf"]
        rows["net"] = {key: rows["current"][key] - rows["baseline"][key] for key in rows["current"]}
        totals[label] = rows
    changed = {p: {"baseline": sides["baseline"].get(p), "current": sides["current"].get(p)}
               for p in sorted(baseline.keys() | worktree.keys()) if baseline.get(p) != worktree.get(p)}
    counts = collections.Counter("added" if p not in baseline else "deleted" if p not in worktree else "modified" for p in changed)
    test_files = {p: row for p, row in changed.items() if test_path(p)}
    test_counts = collections.Counter("added" if row["baseline"] is None else "deleted" if row["current"] is None else "modified" for row in test_files.values())
    gross = {}
    for category in ("all_text", "rust", "rust_non_test_named_paths"):
        deltas = []
        for path, row in changed.items():
            if category == "rust_non_test_named_paths" and test_path(path): continue
            predicate = "text" if category == "all_text" else "rust"
            a, b = (row[side] or {} for side in ("baseline", "current"))
            before = a.get("lines", 0) - a.get("eligible_constants_lf", 0) if a.get(predicate) else 0
            after = b.get("lines", 0) - b.get("eligible_constants_lf", 0) if b.get(predicate) else 0
            deltas.append(after - before)
        gross[category] = {"positive_file_delta_lf": sum(max(n, 0) for n in deltas), "negative_file_delta_lf": sum(min(n, 0) for n in deltas)}
    require(current() == names and all(stamp(ROOT / p) == s for p, s in snapshots.items()), "worktree changed during measurement; rerun")
    owners = {}
    for prefix, limits in IMPORTER_LIMITS.items():
        files = [x for p, x in sides["current"].items() if p.startswith(prefix) and x["rust"]]
        actual = {"files": len(files), "raw_lf": sum(x["lines"] for x in files), "bytes": sum(x["bytes"] for x in files)}
        owners[prefix] = {"limits": limits, "actual": actual, "passed": all(actual[k] <= limits[k] for k in limits)}
    passed = totals["all_text"]["net"]["outside_constants"] <= LIMIT and all(o["passed"] for o in owners.values())
    def partition(files):
        return {p: {k: x[k] for k in ("lines", "eligible_constants_lf", "eligible_ranges")}
                for p, x in files.items() if p.startswith(CONSTANTS)}

    partitions = {side: partition(files) for side, files in sides.items()}
    head = git("rev-parse", "HEAD").decode().strip()
    head_files = {}
    for entry in git("ls-tree", "-rz", head, "--", CONSTANTS).split(b"\0"):
        if entry:
            header, path = entry.split(b"\t", 1)
            mode, kind, oid = header.split()
            require(mode in (b"100644", b"100755") and kind == b"blob", f"non-regular HEAD: {path!r}")
            head_files[os.fsdecode(path)] = describe(os.fsdecode(path), git("cat-file", "blob", oid.decode()))
    partitions["head"] = partition(head_files)
    report = {"passed": passed, "baseline": BASE, "head": head, "limit": LIMIT, "importer_limits": owners,
              "method": "Net raw LF in all tracked + nonignored untracked UTF-8/no-NUL regular text files. Only occupied data-definition lines in symphonia-constants are exempt. Rust net is diagnostic. Importer and CLI caps apply independently.",
              "constants_partitions": partitions,
              "totals": totals, "changed_files": dict(counts), "test_named_changed_files": dict(test_counts),
              "test_named_paths": list(test_files), "gross_file_deltas": gross,
              "test_measurement_note": "Path labels only; inline tests remain charged. Exact AST production/test counts are a separate audit, not a budget exemption.",
              "constants_changed_paths_for_relocation_audit": [p for p in changed if p.startswith("crates/symphonia-constants/")],
              "binary_files": {s: sum(not x["text"] for x in rows.values()) for s, rows in sides.items()}, "files": changed}
    if args.json: print(json.dumps(report, indent=2))
    else:
        print(f"{'PASS' if passed else 'FAIL'}: baseline {BASE}; outside-constant limit {LIMIT:,}")
        for label, rows in totals.items():
            print(label, json.dumps(rows, sort_keys=True))
        print("importer limits", json.dumps(owners, sort_keys=True))
        print("changed files", dict(counts), "; use --json for per-file hashes/counts")
        print("test-named changed files", dict(test_counts), "; gross file deltas", gross)
    return 0 if passed else 1


if __name__ == "__main__":
    try: sys.exit(main())
    except (AssertionError, OSError, subprocess.SubprocessError, ValueError) as error:
        print(f"FAIL: {error}", file=sys.stderr); sys.exit(2)
