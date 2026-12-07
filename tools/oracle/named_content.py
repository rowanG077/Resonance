"""Current named documents and oracle-only pins; no legacy cooked reader.

The evidence directory is outside the editable library. It owns copies of the
original bytes used by the observer; cooked files remain pinned at their actual
paths and are admitted by the Rust production readers when evidence is consumed.
"""
import copy
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import struct
import subprocess
import effect_sources
import resolved_content


def write_fixture_descriptor(root):
    descriptor = resolved_content.command("content-descriptor")
    root.mkdir(parents=True, exist_ok=True)
    (root / "content.jsonc").write_text(json.dumps(descriptor))


def logical(path):
    if (not isinstance(path, str) or not path or "\\" in path or ":" in path
            or "\0" in path or path.startswith("/")
            or any(part in ("", ".", "..") for part in path.split("/"))):
        raise ValueError(f"invalid current content path: {path!r}")
    return path


def object_pairs(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def stored(path, data):
    """Keep one content-addressed evidence copy and return its pin."""
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        with path.open("xb") as stream:
            stream.write(data)
    except FileExistsError:
        if path.read_bytes() != data:
            raise ValueError(f"evidence collision: {path}")
    return dict(path=str(path), sha256=hashlib.sha256(data).hexdigest())


def same_evidence(first, second):
    """Compare identities while allowing independent copies of original evidence."""
    def signatures(pins):
        return {name: pin["sha256"] for name, pin in pins.items()}

    return (first["version"] == second["version"] == 1
            and first["entry"] == second["entry"]
            and first["source"]["sha256"] == second["source"]["sha256"]
            and first.get("effect_templates") == second.get("effect_templates")
            and first.get("source_inputs", {}) == second.get("source_inputs", {})
            and signatures(first.get("media", {})) == signatures(second.get("media", {}))
            and signatures(first["files"]) == signatures(second["files"]))


def enemy_events(execution):
    """Direct attacks and physical callbacks share the same timed track."""
    if not isinstance(execution, dict):
        return []
    return execution.get("physical", execution).get("attack", {}).get("events", [])


class Snapshot:
    def __init__(self, root, evidence_directory=None):
        self.root = resolved_content.regular(root)
        self.evidence_directory = None if evidence_directory is None else Path(evidence_directory).resolve()
        if self.evidence_directory is not None and self.evidence_directory.is_relative_to(self.root):
            raise ValueError("oracle evidence must be outside the editable library")
        self.files = {}
        self.bindings = {}
        self.media_pins = {}
        self.documents = {}
        self.enemies = {}
        self.observations = {}
        self.source_inputs = {}
        self.json("content.jsonc")  # The production decoder validates the descriptor.

    def media(self, name):
        _, marker, member = logical(name).partition("#")
        if not marker:
            return {"source": name}
        if "/" in member or "#" in member:
            raise ValueError(f"invalid media member: {name}")
        if name not in self.bindings:
            self.accept(resolved_content.command("observe-document", "--assets", self.root,
                                                "--path", name))
        return copy.deepcopy(self.bindings[name])

    def physical(self, path):
        file = resolved_content.regular(path)
        if not file.is_relative_to(self.root) or not file.is_file():
            raise ValueError(f"content resource escapes its library: {path}")
        return file

    def read(self, path):
        logical(path)
        if "#" in path:
            selected = self.media(path)
            if "silence" in selected:
                raise ValueError(f"silent recording {path} has no file")
            path = logical(selected["source"])
        if path not in self.files and path.endswith(".jsonc"):
            self.accept(resolved_content.command("observe-document", "--assets", self.root,
                                                "--path", path))
            if path not in self.files:
                raise FileNotFoundError(path)
        if path not in self.files:
            physical = self.physical(self.root / path)
            with physical.open("rb") as stream:
                data = stream.read(256 * 1024 * 1024 + 1)
            if len(data) > 256 * 1024 * 1024:
                raise ValueError(f"oracle content exceeds read limit: {path}")
            self.files[path] = (data, dict(path=str(physical), sha256=hashlib.sha256(data).hexdigest()))
        return self.files[path][0]

    def accept(self, observed):
        sources = observed["source_inputs"]
        if self.source_inputs and self.source_inputs != sources:
            raise ValueError("library metadata generation changed during observation")
        for pin in sources.values():
            if resolved_content.digest(pin["path"]) != pin["sha256"]:
                raise ValueError(f"metadata source changed: {pin['path']}")
        self.source_inputs = sources
        for name, binding in observed["media"].items():
            logical(name)
            if name in self.bindings:
                if self.bindings[name] != binding:
                    raise ValueError(f"selected media binding changed during observation: {name}")
                continue
            if self.evidence_directory is not None:
                data = json.dumps(binding, sort_keys=True, separators=(",", ":")).encode()
                self.media_pins[name] = stored(self.evidence_directory / "media" / f"{name}.json", data)
            self.bindings[name] = copy.deepcopy(binding)
        for path, pin in observed["files"].items():
            logical(path)
            if "text" in pin:
                data = pin["text"].encode()
                if hashlib.sha256(data).hexdigest() != pin["sha256"]:
                    raise ValueError(f"invalid canonical metadata: {path}")
                if self.evidence_directory is not None:
                    retained = stored(self.evidence_directory / "documents" / path, data)
                else:
                    retained = sources.get(pin["path"]) or resolved_content.pin(self.physical(pin["path"]))
            else:
                physical = self.physical(pin["path"])
                data = physical.read_bytes()
                retained = dict(path=str(physical), sha256=hashlib.sha256(data).hexdigest())
                if retained["sha256"] != pin["sha256"]:
                    raise ValueError(f"selected media changed: {path}")
            if path in self.files and self.files[path][0] != data:
                raise ValueError(f"selected input changed during observation: {path}")
            self.files[path] = data, retained
        self.documents.update(observed["documents"])
        return observed

    def observe(self, domain):
        if domain not in self.observations:
            self.observations[domain] = self.accept(resolved_content.command("observe-rules", "--assets", self.root, "--domain", domain))
        return self.observations[domain]

    def entry(self, kind, path):
        key = kind, logical(path)
        if key not in self.observations:
            self.observations[key] = self.accept(resolved_content.command("observe-entry", "--assets", self.root, "--kind", kind, "--entry", path))
        return copy.deepcopy(self.observations[key]["value"])

    def json(self, path):
        self.read(path)
        return copy.deepcopy(self.documents[path])

    def dependency_hashes(self):
        return {path: pin["sha256"] for path, pin in self.source_inputs.items()}

    def original(self, mapping, key):
        matches = [int(identity) for identity, target in self.mapping(mapping).items() if target == key]
        if len(matches) != 1:
            raise ValueError(f"native observation requires one explicit original binding for {key}")
        return matches[0]

    def mapping(self, path):
        mapping = self.json(path)
        if not isinstance(mapping, dict):
            raise ValueError(f"invalid ID mapping: {path}")
        for key, value in mapping.items():
            if not key.isascii() or not key.isdigit() or str(int(key)) != key or int(key) > 0xffffffff:
                raise ValueError(f"invalid machine ID in {path}: {key}")
            logical(value)
        return mapping

    def resolve(self, mapping, identity, entry=None):
        target = self.mapping(mapping).get(str(identity))
        return None if target is None else logical(f"{target}/{entry}" if entry else target)

    def techniques(self):
        return self.observe("techniques")["catalogue"]

    def technique(self, original):
        observed = self.observe("techniques")
        return observed["catalogue"]["definitions"][observed["artes"][str(original)]]

    def native_learning(self):
        observed = self.observe("techniques")
        originals = {}
        for original, key in observed["artes"].items():
            if 1 <= int(original) <= 252:
                if key in originals:
                    raise ValueError(f"ambiguous original learning arte: {key}")
                originals[key] = int(original)
        return {original: [originals[key] for key in observed["catalogue"]["learning"][observed["characters"][str(original)]] if key in originals]
                for original in range(1, 10)}

    def source_learning(self, state):
        """Check physical learned-bit slots against the observed original tables."""
        learning = self.native_learning()
        for original in range(1, 10):
            address = 0x80202dc8 + (original - 1) * 0x29
            count = state.read(address, "B")
            if count > 40:
                raise ValueError("invalid original learning table")
            observed = [state.read(address + 1 + slot, "B") for slot in range(count)]
            if learning[original] != observed:
                raise ValueError(f"current learning order differs from original table for {original}")
        return learning

    def unison_placements(self):
        observed = self.observe("unison")
        matching = observed["matching"]
        arte_bindings = self.mapping("bindings/artes.jsonc")
        result = {}
        for original, key in arte_bindings.items():
            if key not in observed["unison"]["placements"]:
                continue
            row = observed["unison"]["placements"][key]
            ingredient = row.get("matches") or key
            groups = [int(id) for id, target in matching.items() if target == ingredient]
            if len(groups) != 1:
                raise ValueError(f"ambiguous native matching group for {key}")
            result[int(original)] = dict(native_id=groups[0], altitude=row["altitude"], distance=row["distance"], duration=row["duration"])
        return result

    def formations(self):
        return self.observe("formations")

    def formation(self, original):
        observed = self.formations()
        return observed["records"][observed["formations"][str(original)]]

    def native_formation_enemies(self, original):
        formation = self.formation(original)
        return [self.original("bindings/enemies.jsonc", formation["resources"][actor["resource"]]["enemy"]) for actor in formation["actors"]]

    def monster(self, original):
        observed = self.observe("monsters")
        return observed["monsters"][observed["bindings"][str(original)]]

    def item(self, key):
        return self.observe("items")["items"][key]

    def scene_path(self, identity):
        return self.resolve("bindings/scenes.jsonc", identity, "scene.jsonc")

    def stored_scene_path(self, native, arte):
        """Use the native skill binding for archive identity and the current arte for artwork."""
        if arte is None or str(arte) not in self.mapping("bindings/skills.jsonc"):
            return False, self.scene_path(native)
        entry = self.resolve("bindings/artes.jsonc", arte, "arte.jsonc")
        skill = self.json(entry).get("skill") if entry else None
        return True, logical(f"{skill}/scene.jsonc") if skill else None

    def arena_path(self, identity):
        return self.resolve("bindings/arenas.jsonc", identity, "arena.jsonc")

    def arena(self, path):
        return self.entry("arena", path)

    def world_encounters(self):
        observed = self.observe("world")
        return observed["entry"], observed

    def rig(self, mesh, targets):
        """Prepare the joint interface used by observers from the current GLB."""
        data = self.read(mesh)
        if len(data) < 20 or data[:4] != b"glTF" or struct.unpack_from("<I", data, 4)[0] != 2:
            raise ValueError(f"model must be a glTF 2.0 GLB: {mesh}")
        total, length, kind = struct.unpack_from("<III", data, 8)
        if total != len(data) or kind != 0x4e4f534a or 20 + length > total:
            raise ValueError(f"invalid model GLB chunks: {mesh}")
        nodes = json.loads(data[20:20+length], object_pairs_hook=object_pairs)["nodes"]
        indexed = {}
        for node, value in enumerate(nodes):
            bone = value.get("extras", {}).get("resonance_bone")
            if bone is not None:
                if not isinstance(bone, int) or bone < 0 or bone in indexed:
                    raise ValueError(f"invalid gameplay node index: {mesh}")
                indexed[bone] = node
        if sorted(indexed) != list(range(len(indexed))):
            raise ValueError(f"noncontiguous gameplay node indices: {mesh}")
        indices = {node: bone for bone, node in indexed.items()}
        parents = {}
        for parent, node in enumerate(nodes):
            for child in node.get("children", []):
                if child in parents or not 0 <= child < len(nodes):
                    raise ValueError(f"invalid model hierarchy: {mesh}")
                parents[child] = parent
        def indexed_parent(node):
            seen = {node}
            while node in parents:
                node = parents[node]
                if node in seen:
                    raise ValueError(f"cyclic model hierarchy: {mesh}")
                seen.add(node)
                if node in indices:
                    return indices[node]
            return None
        bones = [dict(name=nodes[node]["name"], parent=indexed_parent(node))
                 for _, node in sorted(indexed.items())]
        attachments = {}
        for slot, target in targets.items():
            matching = [index for index, bone in enumerate(bones) if bone["name"] == target]
            if len(matching) != 1:
                raise ValueError(f"absent or ambiguous attachment joint: {target}")
            attachments[slot] = matching[0]
        return dict(skeleton=dict(bones=bones), attachments=attachments)

    def body_mesh(self, definition):
        part = self.json(f'{logical(definition["model"])}/model.jsonc')["parts"][0]
        return part["mesh"]

    def enemy_inputs(self, identity):
        if identity not in self.enemies:
            self.enemies[identity] = self.accept(resolved_content.command("observe-enemy", "--assets", self.root, "--original", identity))
        return self.enemies[identity]

    def enemy_entry(self, identity):
        path = self.enemy_inputs(identity)["entry"]
        return path, self.json(path)

    def enemy_execution(self, identity, row, package=None):
        observed = self.enemy_inputs(identity)
        choice = observed["rules"]["actions"]["rows"][row].get("execution")
        if choice is None:
            return None
        if isinstance(choice, str):
            action = observed["actions"][choice]["execution"]
            if action["kind"] != "enemy":
                raise ValueError(f"action {choice} has no original enemy track")
            return copy.deepcopy(action["track"])
        arte = observed["documents"][f'{choice["spell"]}/arte.jsonc']
        key = arte["action"]
        if observed["actions"][key]["execution"]["kind"] != "cast" or package is None:
            raise ValueError(f"action {key} needs an explicit original cast input")
        from enemy_catalogue import ACTION_BYTES, COMMON_SPELL_START, section
        _, rows = section(resolved_content.read_bytes(package), 10)
        magic = struct.unpack_from(">H", rows, row * ACTION_BYTES + 64)[0]
        if magic < COMMON_SPELL_START:
            raise ValueError("cast action disagrees with its original package row")
        # This is independent original observation metadata, never Rules.
        return {"spell": magic}

    def enemy_rules(self, identity):
        return copy.deepcopy(self.enemy_inputs(identity)["rules"])

    def enemy_projectiles(self, identity, package):
        executable = os.environ.get("RESONANCE_IMPORT", str(Path(__file__).resolve().parents[2] / "target/debug/resonance-import"))
        observed = json.loads(subprocess.check_output([executable, "inspect-enemy-projectiles", "--package", str(resolved_content.regular(package)), "--assets", str(self.root), "--original", str(identity)]))
        for path, signature in observed["files"].items():
            if hashlib.sha256(self.read(path)).hexdigest() != signature:
                raise ValueError(f"projectile artwork changed: {path}")
        return observed["projectiles"]

    def enemy_artwork(self, identity):
        return self.enemy_entry(identity)[1].get("artwork")

    def enemy(self, identity):
        observed = self.enemy_inputs(identity)
        preview = observed["body"]["model"] if observed["body"] is not None else None
        return observed["entry"], copy.deepcopy(observed["rules"]), copy.deepcopy(preview)

    def effects(self, path):
        return self.entry("effects", path)

    def scene(self, path):
        prepared = self.entry("scene", path)
        scene = dict(self.json(path), **prepared["scene"])
        effects = prepared["effects"]
        if effects is None:
            raise ValueError("native scene observation requires its declared effects bank")
        self.observations.setdefault(("effects", scene["effects"]), dict(value=effects))
        art = effects.get("art") or {}
        return dict(scene, models=art.get("models", {}), textures=art.get("textures", {}).get("scene", [])), effects

    def evidence(self, entry, original):
        """Seal the exact current inputs already read, plus independent original bytes."""
        if self.evidence_directory is None:
            raise ValueError("an external directory is required to write oracle evidence")
        logical(entry)
        if entry not in self.files:
            raise ValueError(f"evidence entry was not captured: {entry}")
        signature = hashlib.sha256(original).hexdigest()
        source = stored(self.evidence_directory / "original" / f"{signature}.bin", original)
        result = dict(version=1, entry=entry, source=source, source_inputs=self.source_inputs)
        if original[:4] == b"ef1\0":
            result['effect_templates'] = effect_sources.members(original, self.effects(entry)['actors'])
        result["files"] = {path: pin for path, (_, pin) in sorted(self.files.items())}
        if self.media_pins:
            result["media"] = self.media_pins.copy()
        return result


def spell_package(usual, native):
    """Locate a spell by its executable table ID, independently of cooked metadata."""
    usual = Path(usual)
    module = usual.parent.parent / "US_r_Top2Btl.rel"
    data = module.read_bytes()
    table = struct.unpack_from(">I", data, 0x10)[0]
    directory = (struct.unpack_from(">I", data, table + 5 * 8)[0] & ~1) + 0xfe0
    offsets = struct.unpack_from(">121I", data, directory)
    index = native - 200
    if not 1 <= index < len(offsets):
        raise ValueError(f"invalid original spell ID: {native}")
    archive = usual.with_name("BTLmagic.dat")
    start = offsets[index]
    if not start and index != 1:
        raise ValueError(f"missing original spell: {native}")
    end = next((value for value in offsets[index + 1:] if value > start), archive.stat().st_size)
    if not 0 <= start < end <= archive.stat().st_size:
        raise ValueError(f"invalid original spell range: {native}")
    with archive.open("rb") as stream:
        stream.seek(start)
        package = stream.read(end - start)
    return package


def scene_effect_range(package):
    pointers = struct.unpack_from(">68I", package, 4)
    start = pointers[0]
    end = min([value for value in pointers if value > start] + [len(package)])
    if not 4 + 68 * 4 <= start < end <= len(package) or package[start:start + 4] != b"ef1\0":
        raise ValueError("invalid original stored effect range")
    return [start, end]
