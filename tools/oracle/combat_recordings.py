"""Check compact combat fixtures against the original Dolphin capture archive.

Only the observer's data is read. No game, compiled player or installed library
provides expected values. Archive filenames are never used as output paths.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile

import battle_artes
from battle_state import inspect_battle
from resolved_content import digest, read_bytes, read_json, regular
from state import State


CRATES = Path(__file__).absolute().parents[2] / "crates"
DISC = "e9328d7b825269d1d834c3c53fa71cef6b8e4b973b516113d5a53f32bff1bce3"
CAST_MOVIE = "34b4b6603b8ce12afbcef5dfeda1e50bb5b33cd0af598e7e9c09fa245f07cc3d"
EFFECTS = {
    # Flag word and bit, countdown word and shift.
    "attack_up": ("flags0", 12, "up0", 16),
    "defense_up": ("flags0", 13, "up0", 0),
    "enchanted": ("flags_hi0", 5, "quartz0", 16),
}


def check(ok, message):
    if not ok:
        raise ValueError(message)


def check_binding(cast, source):
    name = cast["trace"]
    check((cast["character"], cast["arte"]) == (source["actor"], source["shortcut"]),
          f"{name} expected actor {source['actor']} arte {source['shortcut']} "
          f"(selector {source['selector']})")
    check(cast.get("ex", [0] * 4) == source.get("ex", [0] * 4), f"{name} EX loadout")
    expiry = source["expires"]
    expected = [expiry[0], expiry[1] - 1] if expiry else None
    check(cast.get("effect") == expected, f"{name} expected effect {expected}")


def check_casts(rows, sources):
    casts = {cast["trace"]: cast for cast in rows}
    check(casts.keys() == sources.keys(),
          f"missing casts {sources.keys() - casts.keys()}, unknown {casts.keys() - sources.keys()}")
    check(len(casts) == len(rows) == 35, "expected 35 distinct cast recordings")
    catalogue = read_json(battle_artes.MANIFEST)
    identities = set()
    ticks = occupied = effects = 0
    for name, cast in casts.items():
        source = sources[name]
        check_binding(cast, source)
        actor, arte = source["actor"], source["shortcut"]
        identities.add((actor, arte, *source.get("ex", [0] * 4)))
        case = battle_artes.selected(catalogue, f"{actor}:{arte}")
        check(source["selector"] == case["native"], f"{name} native selector")
        for key in (source["state"], cast["sha256"]):
            check(re.fullmatch("[0-9a-f]{64}", key), f"{name} invalid digest")
        start, release, free, idle = (cast[k] for k in ("admission", "release", "free", "idle"))
        check(start < cast["tp"][0][0] < release < free and release < idle, f"{name} clocks")
        end = max(free, idle)
        if source["expires"]:
            condition, expiry = source["expires"]
            check(condition in EFFECTS and expiry > release, f"{name} invalid expiry")
            effects += 1
            end = max(end, expiry)
        ticks += end - start + 1
        occupied += free - release
    check(len(identities) == len({s["state"] for s in sources.values()}) == len(rows),
          "duplicate cast loadout or starting state")
    check((ticks, occupied, effects) == (38223, 3375, 19),
          f"cast coverage: {ticks} visits, {occupied} occupied, {effects} timed effects")
    return casts


def fixtures():
    physics = CRATES / "game/tests/battle_preparation/physics"
    sources = read_json(physics / "resident-sources.json")
    casts = check_casts(read_json(physics / "residents.json"), sources)
    projection, views = read_json(CRATES / "presentation/src/battle_view/fixtures/recorded-views.json")
    states = {name: source["state"] for name, source in sources.items()}
    for shot in views:
        name = shot["trace"]
        check(states.setdefault(name, shot["state"]) == shot["state"], f"{name} snapshot")
    check(len(views) == len({v["state"] for v in views}) == 28
          and len(set(states.values())) == 57
          and sum(len(v["centers"]) for v in views) == 142, "recorded view coverage")
    return casts, sources, projection, views


def recording(root, name):
    folder = regular(root / name)
    if (folder / "live").is_dir():
        folder = regular(folder / "live")
    receipt = read_json(folder / "receipt.json")
    observer = receipt["observer"]
    check(receipt["disc"] == DISC and observer["complete"]
          and not observer["game_memory_modified"] and not observer["debugger_enabled"],
          f"{name} incomplete or modified recording")
    check(digest(folder / "input.dtm") == receipt["movie"], f"{name} input movie")
    return receipt, regular(folder / "trace.jsonl")


def snapshot(path):
    state = State(path)
    battle = inspect_battle(state.ram)
    # Several different shortcuts use the same selector and can produce
    # identical traces. Read the actual assignment from the saved party.
    member = battle_artes.member(state, battle["party_order"][0])
    battle["shortcut"] = state.read(member + battle_artes.SHORTCUT, "H")
    battle["ex"] = list(state.read(member + 0xee).to_bytes(4, "big"))
    return battle


def snapshots(root, wanted):
    found = {}
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "snapshot.s01"
        for folder in (root, root / "slot-review"):
            archive = regular(folder / "snapshots.tar.zst")
            with subprocess.Popen(["zstd", "-dc", "--long=28", archive], stdout=subprocess.PIPE) as stream:
                with tarfile.open(fileobj=stream.stdout, mode="r|") as files:
                    for member in files:
                        if member.isdir():
                            continue
                        check(member.isfile() and member.size < 80_000_000, member.name)
                        raw = files.extractfile(member).read()
                        key = hashlib.sha256(raw).hexdigest()
                        if key in wanted and key not in found:
                            path.write_bytes(raw)
                            found[key] = snapshot(path)
                check(stream.wait() == 0, f"invalid archive {archive}")
    check(found.keys() == wanted, f"missing snapshots {wanted - found.keys()}")
    return found


def observed_effect(name, samples):
    """Find the last active tick before imposing any fixture time window."""
    effect = None
    for condition, (flags, bit, _, _) in EFFECTS.items():
        active = [r["t"] for r in samples if r[flags] & (1 << bit)]
        if active:
            check(effect is None, f"{name} multiple timed effects")
            effect = [condition, active[-1]]
    return effect


def verify_cast(cast, raw, battle, source):
    name = cast["trace"]
    check_binding(cast, source)
    check((battle["formation"], battle["arena"], battle["party_order"][0], battle["shortcut"])
          == (399, 30, source["actor"], source["shortcut"]), f"{name} initial party and shortcut")
    samples = list(map(json.loads, raw.splitlines()))
    selected = [r["t"] for r in samples if r["native0"]]
    slots = [r["t"] for r in samples if r["primary0"] & 0xc00000]
    check(selected and slots, f"{name} missing selector or primary slot")
    # One action-2 visit with the selector cleared precedes idle.
    start, idle = selected[0], selected[-1] + 2
    release, free = slots[0], slots[-1] + 1
    check([start, release, free, idle] == [cast[k] for k in ("admission", "release", "free", "idle")],
          f"{name} recorded clocks")
    effect = observed_effect(name, samples)
    check(cast.get("effect") == effect, f"{name} flags require effect {effect}")
    condition, zero = effect or (None, -1)
    end = max(free, idle, zero + 1)
    rows = [r for r in samples if start - 1 <= r["t"] <= end]
    check([r["t"] for r in rows] == list(range(start - 1, end + 1)), f"{name} combat clock")
    check(all(b["presentation_counter"] == a["presentation_counter"] + 1
              for a, b in zip(rows, rows[1:])), f"{name} skipped presentation")
    check(list(rows[0]["EX0"].to_bytes(4, "big")) == battle["ex"] == source.get("ex", [0] * 4),
          f"{name} EX slots")
    changes = []
    tp = 500
    for r in rows:
        t = r["t"]
        where = f"{name} t{t}"
        selector = source["selector"] if start <= t < idle - 1 else 0
        check(r["native0"] == selector, f"{where} expected native selector {selector}")
        if t < start or t >= idle:
            action = 0x03000000
        elif t < release:
            phase = 0 if t == start else 1 if t < cast["tp"][0][0] else 2
            action = 0x05000000 | phase << 16
        else:
            action = 0x08000000 if t < idle - 1 else 0x02000000
        check(r["action0"] == action, f"{where} caster phase")
        if r["tp0"] & 0xffff != tp:
            tp = r["tp0"] & 0xffff
            changes.append([t, tp])
        occupied = release <= t < free
        check(bool(r["primary0"] & 0xc00000) == occupied
              and not r["secondary0"] & 0xc00000, f"{where} resident slots")
        if occupied:
            check(r["primary0"] & 0xffff == t - release, f"{where} slot age")
        if condition:
            flags, bit, timer, shift = EFFECTS[condition]
            active = release <= t <= zero
            check(bool(r[flags] & (1 << bit)) == active, f"{where} {condition}")
            if active:
                check(r[timer] >> shift & 0xffff == zero - t, f"{where} countdown")
                if condition != "enchanted":
                    check(r["stats0"] >> shift & 0xffff == 10, f"{where} magnitude")
    check(changes == cast["tp"], f"{name} TP payments")
    return end - start + 1


def verify_view(shot, projection, battle, points):
    name = shot["trace"]
    camera = battle["camera"]
    check(camera["projection_matrix"] == projection and camera["viewport"] == [0, 0, 640, 448, 0, 1]
          and camera["up"] == [0, 1, 0] and camera["shake"] == [0, 0, 0]
          and camera["view_matrix"] == [x for row in shot["view"] for x in row]
          and all(camera[k] == shot[k] for k in ("eye", "target")), f"{name} camera")
    for center in shot["centers"]:
        key = (*camera["view_matrix"], *center)
        check(key not in points and any(a["center"] == center for a in battle["actors"]),
              f"{name} actor center {center}")
        points.add(key)


def verify(root):
    casts, sources, projection, views = fixtures()
    names = casts.keys() | {shot["trace"] for shot in views}
    recordings = {name: recording(root, name) for name in sorted(names)}
    battles = snapshots(root, {receipt["state"] for receipt, _ in recordings.values()})
    ticks = 0
    for name, (receipt, trace) in recordings.items():
        raw = read_bytes(trace)
        check(hashlib.sha256(raw).hexdigest() == receipt["trace"], f"{name} observation stream")
        if name in casts:
            cast = casts[name]
            source = sources[name]
            check(receipt["movie"] == CAST_MOVIE and receipt["state"] == source["state"]
                  and receipt["trace"] == cast["sha256"], f"{name} cast provenance")
            ticks += verify_cast(cast, raw, battles[receipt["state"]], source)
    points = set()
    for shot in views:
        name = shot["trace"]
        check(recordings[name][0]["state"] == shot["state"], f"{name} snapshot")
        verify_view(shot, projection, battles[shot["state"]], points)
    print(f"{len(battles)} snapshots, {len(casts)} casts, {ticks} visits, {len(points)} projections")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=regular, help="directory containing the duration recordings")
    verify(parser.parse_args().archive)
