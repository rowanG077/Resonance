"""Ordinary input files and the production JSONC codec for optional observers."""
import hashlib
import json
import os
from pathlib import Path
import subprocess


def command(*arguments):
    executable = os.environ.get("RESONANCE_ORACLE", str(Path(__file__).resolve().parents[2] / "target/debug/resonance-oracle"))
    return json.loads(subprocess.check_output([executable, *map(str, arguments)]))


def regular(path):
    path = Path(path).absolute()
    if any(parent.is_symlink() for parent in (path, *path.parents)):
        raise ValueError(f"symbolic links are unsupported: {path}")
    return path.resolve(strict=True)


def read_bytes(path):
    return regular(path).read_bytes()


def read_json(path):
    path = regular(path)
    return command("decode-json", path) if path.suffix == ".jsonc" else json.loads(path.read_bytes())


def digest(path):
    return hashlib.sha256(read_bytes(path)).hexdigest()


def pin(path):
    return dict(path=str(regular(path)), sha256=digest(path))
