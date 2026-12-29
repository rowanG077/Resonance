import hashlib
import json
from pathlib import Path
import tempfile
import unittest
import struct
import subprocess

from unittest.mock import patch

from named_content import Snapshot, same_evidence, write_fixture_descriptor
import resolved_content


def write(root, path, value):
    target = Path(root) / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(value))


def library(directory):
    root = Path(directory)
    write_fixture_descriptor(root)
    return root


def enemy(root, key, rows=()):
    preview, monster = "models/previews/test", "monsters/test"
    write(root, f"{preview}/model.jsonc", dict(parts=[dict(mesh="body.glb")]))
    stats = dict(hp=1, tp=0, initial_hp=0, initial_tp=0, attack=1, thrust=0, defense=0,
                 intelligence=0, accuracy=0, evasion=0, luck=0, level=1, experience=0, gald=0)
    write(root, f"{monster}/monster.jsonc", dict(name="Test", number=1, location="test",
        category="beast", unseen_count_group=0, statistics=[stats], drops=[None,None],
        drop_chances=[0,0], grade=0, steal=None, steal_chance=0, attack_element=None, preview=preview))
    casting = dict(base_ticks=1, opening_clip="walk", opening_rate=1, opening_blend=0,
                   release_clip="walk", release_rate=1, release_blend=0, release_start=0)
    profile = dict(walk_speed=1, run_speed=2, turn_ticks=1, idle_ticks=1, idle_variation=0,
                   recoil_weight="light", species="unknown", stagger_threshold=1, stagger_ticks=1,
                   guard_reduction=0, guard_pressure_limit=1, armor=0, center_offset=[0,0,0],
                   target_anchor="center", head_anchor=dict(bone="root"), shadow=None, size="small",
                   death_motion="idle", overlimit_bone="root", casting=casting)
    entry = dict(monster=monster, rules=dict(body_collider=dict(radius=35, height=160),
        entry_row="random", profile=profile, actions=dict(rows=rows)))
    write(root, f"{key}/enemy.jsonc", entry)
    return entry


def mesh(name):
    data = json.dumps(dict(asset=dict(version="2.0"), nodes=[
        dict(name=name, extras=dict(resonance_bone=1)),
        dict(name="root", extras=dict(resonance_bone=0), children=[2]),
        dict(name="editor helper", children=[0]),
        dict(name="Armature", children=[1])
    ])).encode()
    data += b" " * (-len(data) % 4)
    return struct.pack("<4sIIII", b"glTF", 2, 20+len(data), len(data), 0x4e4f534a) + data


class NamedContentTests(unittest.TestCase):
    def test_native_skill_uses_the_current_arte_scene(self):
        arte = "battle/artes/test/strike"
        original, replacement = "battle/skills/strike", "battle/skills/replacement"
        with tempfile.TemporaryDirectory() as directory:
            root = library(directory)
            write(root, "bindings/artes.jsonc", {"1":arte})
            write(root, "bindings/skills.jsonc", {"1":original})
            for scene in (original, replacement):
                write(root, f"{scene}/scene.jsonc", dict(duration=100))
            write(root, f"{arte}/action.jsonc",
                  dict(execution=dict(kind="martial", duration=20, recovery=1, events=[])))
            entry = f"{arte}/arte.jsonc"
            write(root, entry, dict(action=arte, rules={}, skill=replacement))
            snapshot = Snapshot(root)
            self.assertEqual(snapshot.stored_scene_path(10, 1), (True, f"{replacement}/scene.jsonc"))
            self.assertIn(entry, snapshot.files)
            write(root, entry, dict(action=arte, rules={}))
            self.assertEqual(Snapshot(root).stored_scene_path(10, 1), (True, None))

    def test_unison_placement_groups_keep_matching_aliases_and_zero_durations(self):
        thrust, other, spell = (f"battle/artes/{name}" for name in ("thrust", "other-thrust", "spell"))
        placement = dict(distance=350, duration=65, altitude=0)
        with tempfile.TemporaryDirectory() as directory:
            root = library(directory)
            artes = {f"{key}/arte.jsonc": dict(action=thrust, rules={}) for key in (thrust, other, spell)}
            artes[f"{thrust}/action.jsonc"] = dict(execution=dict(kind="martial", duration=30, recovery=10, events=[]))
            write(root, "battle/artes.collection.jsonc", artes)
            host = dict(placement=[[0,0,-1],[-1,0,0],[1,0,0],[0,0,1]], minimum_distance=25,
                        short_weapon_penalty=40, restore_height=0.1, windup_rate=0.5, windup_color=[16]*3,
                        entry_recovery=30, combination_recovery=20,
                        prelude=dict(duration=76, first_x=-75, spacing=150, camera_eye=[0,200,1500],
                                     camera_target=[0,75,0], color=[64]*3))
            write(root, "battle/unison.jsonc", dict(host=host, members={}, combinations=[], placements={
                thrust:placement, other:dict(placement, matches=thrust), spell:dict(distance=400, duration=0, altitude=200)}))
            write(root, "bindings/artes.jsonc", {"1":thrust, "210":other, "9":spell})
            matching = {"10":thrust, "216":spell}
            write(root, "bindings/unison-artes.jsonc", matching)
            snapshot = Snapshot(root)
            placements = snapshot.unison_placements()
            for path in (f"{thrust}/action.jsonc", f"{thrust}/arte.jsonc"):
                self.assertEqual(json.loads(snapshot.read(path)), snapshot.json(path))
                self.assertEqual(snapshot.files[path][1], resolved_content.pin(root / "battle/artes.collection.jsonc"))
            self.assertEqual(placements[1], dict(native_id=10, distance=350, duration=65, altitude=0))
            self.assertEqual(placements[1], placements[210])
            self.assertEqual(placements[9], dict(native_id=216, distance=400, duration=0, altitude=200))
            self.assertNotIn(0, placements)
            matching["217"] = spell
            write(root, "bindings/unison-artes.jsonc", matching)
            with self.assertRaisesRegex(ValueError, "ambiguous"):
                Snapshot(root).unison_placements()

    def test_named_formations_keep_alias_ids_spawn_order_and_reserves(self):
        wolf, boar = "battle/enemies/wolf", "battle/enemies/boar"
        wolves, empty = "battle/formations/wolves", "battle/formations/empty"
        pool = "battle/encounter-pools/test"
        with tempfile.TemporaryDirectory() as directory:
            root = library(directory)
            for key in (wolf, boar):
                enemy(root, key)
            write(root, "bindings/enemies.jsonc", {"7":wolf, "12":boar})
            write(root, "bindings/formations.jsonc", {"0":wolves, "1":wolves})
            write(root, f"{wolves}/formation.jsonc", dict(play_music=False, actors=[
                dict(enemy=wolf, count=2, statistics_variant=1),
                dict(enemy=wolf, hidden_name=True, position=[10,20])], reserves=[dict(enemy=boar)]))
            write(root, f"{empty}/formation.jsonc", dict(actors=[]))
            choices = [dict(formation=wolves, weight=30), dict(formation=empty, weight=70)]
            write(root, f"{pool}/pool.jsonc", dict(choices=choices))
            snapshot = Snapshot(root)
            row = snapshot.formation(1)
            self.assertEqual(snapshot.formation(0), row)
            self.assertEqual([actor["resource"] for actor in row["actors"]], [0,0,1])
            self.assertEqual([actor["variant"] for actor in row["actors"]], [1,1,0])
            self.assertEqual(row["actors"][2]["position"], [10,20])
            self.assertEqual(row["resources"], [dict(enemy=wolf, hidden_name=False),
                dict(enemy=wolf, hidden_name=True), dict(enemy=boar, hidden_name=False)])
            self.assertEqual(row["settings"], dict(play_music=False, celebrate=True,
                                                   entry_voice=True, escape_restricted=False))
            self.assertEqual(snapshot.native_formation_enemies(1), [7,7,7])
            self.assertEqual(snapshot.original("bindings/enemies.jsonc", row["resources"][2]["enemy"]), 12)
            self.assertEqual(snapshot.formations()["pools"][pool]["choices"], choices)
            with self.assertRaises(KeyError):
                snapshot.formation(2)

    def test_world_encounters_follow_the_selected_world_resource(self):
        with tempfile.TemporaryDirectory() as directory:
            root = library(directory)
            write(root, "bindings/arenas.jsonc", {})
            write(root, "world/models/sky/model.jsonc", dict(parts=[dict(mesh="sky.glb")]))
            entry = "world/encounters.jsonc"
            world = dict(
                script="world/scenario.sym", movement="world/movement.jsonc", encounters=entry,
                continents=dict(sylvarant="a.jsonc", tethe_alla="b.jsonc"),
                dust=["dust.ktx2"] * 4, skies=["world/models/sky"] * 2, sky_fog_colors=[[0,0,0]] * 2)
            base, later = "battle/encounter-pools/ordinary", "battle/encounter-pools/late"
            formation = "battle/formations/empty"
            write(root, f"{formation}/formation.jsonc", dict(actors=[]))
            for pool in (base, later):
                write(root, f"{pool}/pool.jsonc", dict(choices=[dict(formation=formation, weight=1)]))
            continent = dict(arenas={}, grid=[[0] * 24 for _ in range(18)])
            region = dict(id=0, groups={})
            encounters = dict(
                default_group=base, surface_terrain={}, docks=[], later_story=100,
                sylvarant=dict(continent, regions={"coast": region}),
                tethe_alla=dict(continent, regions={"port": dict(region, later={"grassland": later})}))
            write(root, "world.collection.jsonc", {"world/world.jsonc":world, entry:encounters})
            snapshot = Snapshot(root)
            path, observed = snapshot.world_encounters()
            for key in ("world/world.jsonc", entry):
                self.assertEqual(snapshot.files[key][1], resolved_content.pin(root / "world.collection.jsonc"))
            self.assertEqual(path, entry)
            self.assertEqual([row["kind"] for row in observed["worlds"]],
                             ["sylvarant", "tethe_alla", "tethe_alla_late"])
            self.assertEqual([row["areas"][0]["encounter_groups"][0] for row in observed["worlds"]],
                             [[base, base], [base, base], [later, later]])
            self.assertEqual(set(observed["files"]), {"world/world.jsonc", entry, "bindings/arenas.jsonc"})

    def test_enemy_rules_keep_action_keys_and_cache_selected_tracks(self):
        with tempfile.TemporaryDirectory() as directory:
            root = library(Path(directory) / "library")
            owner = "battle/enemies/test"
            action = "battle/artes/test/spit"
            row = dict(weight=100, requirements=dict(difficulty=dict(start=0,end=2)), range=[0,100],
                       approach_range=100, guard_chance=0, execution=action)
            physical = "battle/artes/test/physical"
            spell, cast = "battle/artes/test/rain", "battle/artes/test/shared-rain"
            entry = enemy(root, owner, [row, row, dict(row, execution=physical), dict(row, execution=dict(spell=spell))])
            entry["artwork"] = dict(model="models/previews/test")
            write(root, f"{owner}/enemy.jsonc", entry)
            (root / "body.glb").write_bytes(mesh("hand"))
            (root / "unused.glb").write_bytes(mesh("unused"))
            write(root, "bindings/enemies.jsonc", {"0":owner})
            hit = dict(kind="slash", power="normal")
            effect = dict(bank=0,member=0)
            contact = dict(duration=2, groups=[0], shape=dict(kind="box"), radius=3, height=1, hit=hit)
            shot = dict(velocity=[0,0,1], motion={}, contact=dict(shape=dict(kind="box"), recoil_direction="travel", radius=1, height=1),
                        birth_effect=effect, ground_effect=effect, trail_effect=effect)
            attack = dict(duration=20, recovery_ticks=1, recovery_pose=dict(clip="walk", rate=1, blend=0),
                          events=[[1,dict(projectile=dict(definition=shot, hit=hit))], [2,dict(contact=contact)],
                                  [3,dict(continue_contact=contact)],
                                  [4,dict(ground_projectiles=dict(definitions=[shot,shot], hit=hit, retreat=2))],
                                  [5,dict(pose=dict(clip="slot-43"))],
                                  [6,dict(partial_pose=dict(first_bone=1, pose=dict(clip="walk")))]])
            spit = dict(execution=dict(kind="enemy", track=dict(attack=attack)))
            write(root, f"{action}/action.jsonc", spit)
            # A physical callback names the arte. Its party action is independent of the enemy track.
            party = "battle/artes/test/party-strike"
            write(root, f"{party}/action.jsonc",
                  dict(execution=dict(kind="martial", duration=20, recovery=1, events=[])))
            write(root, f"{physical}/arte.jsonc", dict(action=party, rules={}))
            strike = dict(physical=dict(callbacks=dict(arte=physical), attack=attack))
            write(root, f"{physical}/action.jsonc", dict(execution=dict(kind="enemy", track=strike)))
            rain = dict(action=cast, rules=dict(capabilities=dict(spell=True)))
            cast_action = dict(execution=dict(kind="cast", release=dict(kind="scene", scene="battle/scenes/rain")))
            write(root, f"{spell}/arte.jsonc", rain)
            write(root, "battle/scenes/rain/scene.jsonc", dict(
                duration=120, effects="battle/scenes/rain/effects.jsonc", stage_color=[64] * 3,
                camera=dict(minimum_distance=300, minimum_elevation=10),
                recovery=[dict(ticks=[1], duration=1, origin="center", targets=dict(kind="living_allies"),
                               benefits=[dict(kind="hp", percent=20)])]))
            write(root, f"{cast}/action.jsonc", cast_action)
            snapshot = Snapshot(root)
            self.assertEqual([row["execution"] for row in snapshot.enemy_rules(0)["actions"]["rows"]],
                             [action, action, physical, dict(spell=spell)])
            first = snapshot.enemy_execution(0,0)
            with patch.object(resolved_content, "command", wraps=resolved_content.command) as query:
                self.assertEqual(first, snapshot.enemy_execution(0,1))
                selected = snapshot.enemy_execution(0,2)["physical"]
                self.assertEqual(selected["callbacks"]["arte"], physical)
                self.assertEqual(selected["attack"], first["attack"])
                # Only the independently observed package binds the cast to an original spell ID.
                from enemy_catalogue import ACTION_BYTES, PACKAGE_HEADER_BYTES
                raw = bytearray(PACKAGE_HEADER_BYTES + 4 * ACTION_BYTES)
                struct.pack_into(">H", raw, 10, PACKAGE_HEADER_BYTES)
                struct.pack_into(">H", raw, PACKAGE_HEADER_BYTES + 3 * ACTION_BYTES + 64, 214)
                package = Path(directory) / "enemy.bin"
                package.write_bytes(raw)
                self.assertEqual(snapshot.enemy_execution(0,3,package), {"spell":214})
                with self.assertRaises(ValueError):
                    snapshot.enemy_execution(0,3)
                query.assert_not_called()
            self.assertEqual(snapshot.enemy_artwork(0)["model"], entry["artwork"]["model"])
            events = first["attack"]["events"]
            self.assertEqual([at for at, _ in events], [1,2,3,4,5,6])
            from arte_equivalence import presentation_requirements
            slots = snapshot.enemy_inputs(0)["motion_slots"]
            self.assertEqual(presentation_requirements(events[4:], None, [], slots)["poses"],
                             [dict(clip=43, first_bone=None), dict(clip=1, first_bone=1)])
            self.assertTrue(presentation_requirements(events[4:5], None, [43], slots)["retained_pose"])
            projectile = events[0][1]["projectile"]
            self.assertEqual(projectile["definition"]["velocity"], [0,0,1])
            self.assertEqual(projectile["definition"]["acceleration"], [0,0,0])
            self.assertFalse(projectile["definition"]["clamp_ground"])
            self.assertFalse(projectile["definition"]["contact"]["survives_contact"])
            self.assertEqual(projectile["hit"]["power"], "normal")
            self.assertEqual(projectile["hit"]["cooldown"], 30)
            self.assertEqual(events[1][1]["contact"]["radius"], 3)
            self.assertEqual(events[2][1]["continue_contact"], events[1][1]["contact"])
            ground = events[3][1]["ground_projectiles"]
            self.assertEqual(ground["definitions"], [projectile["definition"]] * 2)
            self.assertEqual((ground["hit"], ground["retreat"]), (projectile["hit"], 2))
            self.assertEqual(set(snapshot.files), {
                "content.jsonc", "bindings/enemies.jsonc", f"{owner}/enemy.jsonc",
                f"{action}/action.jsonc", f"{physical}/action.jsonc", f"{spell}/arte.jsonc", f"{cast}/action.jsonc",
                "monsters/test/monster.jsonc", "models/previews/test/model.jsonc", "body.glb",
            })
            del entry["artwork"]
            write(root, f"{owner}/enemy.jsonc", entry)
            shot["velocity"][2] = 42
            write(root, f"{action}/action.jsonc", spit)
            replacement = "battle/artes/test/alternate-rain"
            write(root, f"{replacement}/action.jsonc", cast_action)
            write(root, f"{spell}/arte.jsonc", dict(rain, action=replacement))
            self.assertEqual(snapshot.enemy_execution(0,0), first)
            fresh = Snapshot(root)
            self.assertIsNone(fresh.enemy_artwork(0))
            self.assertEqual(fresh.enemy_execution(0,3,package), {"spell":214})
            self.assertIn(f"{replacement}/action.jsonc", fresh.files)
            self.assertNotIn(f"{cast}/action.jsonc", fresh.files)
            self.assertEqual(fresh.enemy_execution(0,0)["attack"]["events"][0][1]["projectile"]["definition"]["velocity"][2], 42)
            entry["version"] = 1
            write(root, f"{owner}/enemy.jsonc", entry)
            with self.assertRaises(subprocess.CalledProcessError):
                Snapshot(root).enemy_entry(0)

    def test_models_resolve_named_attachments_from_glb_without_rig_documents(self):
        with tempfile.TemporaryDirectory() as directory:
            root = library(directory)
            model = "models/previews/test"
            entry = f"{model}/model.jsonc"
            def load(snapshot, name):
                body = snapshot.body_mesh(dict(model=model))
                return snapshot.rig(body, {"0":name})

            write(root, entry, dict(parts=[dict(mesh="body.glb")]))
            (root / "body.glb").write_bytes(mesh("hand"))
            snapshot = Snapshot(root)
            rig = load(snapshot, "hand")
            self.assertEqual(rig["attachments"], {"0":1})
            self.assertEqual(rig["skeleton"]["bones"], [
                dict(name="root", parent=None), dict(name="hand", parent=0)])
            self.assertEqual(set(snapshot.files), {"content.jsonc", entry, "body.glb"})
            write(root, entry, dict(parts=[dict(mesh="finger.glb")]))
            (root / "finger.glb").write_bytes(mesh("finger"))
            self.assertEqual(load(Snapshot(root), "finger")["attachments"], {"0":1})
            self.assertEqual(load(snapshot, "hand"), rig)

    def test_scene_uses_current_references_and_seals_nested_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = library(Path(directory) / "library")
            evidence = Path(directory) / "proof"
            write(root, "bindings/scenes.jsonc", {"214": "battle/scenes/rain"})
            write(root, "battle/scenes/rain/scene.jsonc", dict(duration=120,
                effects="battle/scenes/rain/effects.jsonc"))
            atlas = root / "_packed/rain.ktx2"
            atlas.parent.mkdir()
            atlas.write_bytes((Path(__file__).resolve().parents[2] / "resources/input-prompts/atlas.ktx2").read_bytes())
            pages = {
                "sprites#rain": dict(source="_packed/rain.ktx2", region=[1, 2, 128, 128]),
                "sprites#mist": dict(source="_packed/rain.ktx2", region=[0, 0, 128, 128]),
            }
            write(root, "sprites.collection.jsonc", pages)
            images = [dict(image=name, size=[128, 128]) for name in pages]
            write(root, "battle/scenes/rain/effects.jsonc", dict(programs=[[]],
                artwork=dict(textures={"scene":[dict(images=images)]})))
            snapshot = Snapshot(root, evidence)
            path = snapshot.scene_path(214)
            self.assertEqual(path, "battle/scenes/rain/scene.jsonc")
            scene, bank = snapshot.scene(path)
            self.assertEqual(scene["duration"], 120)
            self.assertEqual(scene["projectiles"], [])
            self.assertNotIn("battle/scenes/rain/rules.jsonc", snapshot.files)
            self.assertEqual(bank["programs"], [[]])
            self.assertEqual(scene["textures"][0]["images"], images)
            self.assertEqual(snapshot.bindings, pages)
            self.assertNotIn("source_sha256", scene)
            self.assertNotIn("files", scene)
            original = b"original package bytes"
            proof = snapshot.evidence(path, original)
            self.assertEqual(Path(proof["source"]["path"]).read_bytes(), original)
            self.assertEqual(proof["source"]["sha256"], hashlib.sha256(original).hexdigest())
            self.assertIn("battle/scenes/rain/effects.jsonc", proof["files"])
            self.assertEqual({name: pin for name, pin in proof["files"].items() if not name.endswith(".jsonc")},
                             {"_packed/rain.ktx2": resolved_content.pin(atlas)})
            self.assertIs(snapshot.read("sprites#rain"), snapshot.read("sprites#mist"))
            for name, page in pages.items():
                self.assertEqual(json.loads(Path(proof["media"][name]["path"]).read_bytes()), page)
            self.assertFalse(same_evidence(proof, dict(proof, media={})))
            write(root, "battle/scenes/rain/effects.jsonc", {})
            self.assertEqual(snapshot.effects(scene["effects"])["programs"], [[]])
            fresh = Snapshot(root, Path(directory) / "fresh-proof")
            self.assertEqual(fresh.media("sprites#rain"), pages["sprites#rain"])
            self.assertNotIn("_packed/rain.ktx2", fresh.files)
            self.assertEqual(fresh.read("sprites#rain"), atlas.read_bytes())
            fresh.scene_path(214)
            fresh.scene(path)
            self.assertFalse(same_evidence(proof, fresh.evidence(path, original)))
            self.assertFalse((root / "sources.json").exists())
            self.assertFalse((root / "evidence").exists())

    def test_compact_effect_defaults_and_fixed_values_keep_explicit_edits(self):
        with tempfile.TemporaryDirectory() as directory:
            root = library(directory)
            value = dict(programs=[[dict(at=1, kind="spawn", particle="spark",
                birth=dict(velocity=[None,0,None], lifetime=30, random_draws=1,
                    size=[dict(min=1,max=5,step=2,draw=0,reverse=True),None,None])) ]],
                templates=dict(spark=dict(kind="particle",template=dict(state=dict(
                    geometry=dict(Size=dict(value=[1,2,3])),colors=[[0,0,0,0],[128,128,128,128]])),
                    visual=dict(geometry=dict(kind="quad"),orientation="world",texture=dict(kind="untextured"),blend="additive"))))
            effect_path = root / "battle/effects/common/effects.jsonc"
            effect_path.parent.mkdir(parents=True,exist_ok=True)
            effect_path.write_text(json.dumps(value))
            snapshot=Snapshot(root)
            result=snapshot.effects("battle/effects/common/effects.jsonc")
            template=result["actors"][0]["template"]
            self.assertEqual(template["state"]["velocity"],[0,0,0])
            self.assertEqual(template["state"]["colors"][0],[0,0,0,0])
            self.assertIsNone(template["lifetime"])
            self.assertTrue(result["actors"][0]["visual"]["depth_test"])
            birth=result["programs"][0][0]["operation"]["birth"]
            self.assertEqual(birth["velocity"],[None,0,None])
            self.assertEqual(birth["lifetime"],30)
            self.assertEqual(birth["size"][0],dict(min=1,max=5,step=2,draw=0,reverse=True))
            self.assertEqual(birth["random_draws"],1)
            value["templates"]["spark"]["visual"]["depth_test"]=False
            value["templates"]["spark"]["template"]["state"]["velocity"]=[0,7,0]
            effect_path.write_text(json.dumps(value))
            current=Snapshot(root).effects("battle/effects/common/effects.jsonc")
            self.assertFalse(current["actors"][0]["visual"]["depth_test"])
            self.assertEqual(current["actors"][0]["template"]["state"]["velocity"],[0,7,0])
            self.assertEqual(snapshot.effects("battle/effects/common/effects.jsonc"),result)

    def test_canonical_jsonc_evidence_keeps_source_and_selected_bytes_distinct(self):
        with tempfile.TemporaryDirectory() as directory:
            root = library(Path(directory) / "library")
            source = root / "battle/effects/common/effects.jsonc"
            source.parent.mkdir(parents=True)
            source.write_text('// maintained source comment\n{"programs":[[]],}\n')
            snapshot = Snapshot(root, Path(directory) / "proof")
            self.assertEqual(snapshot.json("battle/effects/common/effects.jsonc")["programs"], [[]])
            proof = snapshot.evidence("battle/effects/common/effects.jsonc", b"original")
            selected = proof["files"]["battle/effects/common/effects.jsonc"]
            self.assertNotEqual(selected["sha256"], resolved_content.digest(source))
            self.assertEqual(resolved_content.digest(selected["path"]), selected["sha256"])
            self.assertTrue(Path(selected["path"]).is_relative_to(snapshot.evidence_directory))
            self.assertEqual(resolved_content.read_json(selected["path"]), snapshot.json("battle/effects/common/effects.jsonc"))
            self.assertEqual(proof["source_inputs"][str(source)], resolved_content.pin(source))
            with self.assertRaises(FileNotFoundError):
                resolved_content.digest(root / "absent.jsonc")

    def test_old_documents_and_escaping_paths_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = library(Path(directory) / "library")
            snapshot = Snapshot(root, Path(directory) / "proof")
            (root / "old.json").write_text('{"source_sha256":"old","programs":[],"actors":[]}')
            with self.assertRaises(subprocess.CalledProcessError):
                snapshot.effects("old.json")
            for path in ("../outside", "/absolute", "a//b", "a/./b", "a\\b"):
                with self.assertRaises(ValueError):
                    snapshot.read(path)
            with self.assertRaises(ValueError):
                Snapshot(root, root / "proof")


if __name__ == "__main__":
    unittest.main()
