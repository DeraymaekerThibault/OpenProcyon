import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from imported import ASSETS, needs_assets

from tools.export_campaign import parse_mission
from tools.export_environment import export_environment
from tools.export_nebulae import nebulae, weather_damage
from tools.models import model_path
from tools.source_text import SourceLine
from tools.wot import parse_lines


class EnvironmentExportTests(unittest.TestCase):
    def test_weather_damage_keeps_each_hazards_own_material_table(self):
        fields = (
            "Damage Lower Bound",
            "Damage Upper Bound",
            "Chance of Critical Damage",
            "Chance of Fire",
            "Initial Fire Strength",
        )
        blocks = []
        for hazard, lo in (("Lightning", 20), ("Wind", 5), ("Meteor", 10)):
            lines = [f"00000048 {hazard} Damage Potential", "{"]
            for material in ("Wood", "Reinforced", "Iron", "Cloth", "Stone", "Dragon"):
                lines.extend(
                    f"  {key}: {material} Float {value}"
                    for key, value in zip(
                        fields, (lo, lo + 2, 0.2, 0.1, 3), strict=True
                    )
                )
            lines.append("}")
            blocks.extend(lines)
        nodes, problems = parse_lines(
            [SourceLine("synthetic.wot", i, line) for i, line in enumerate(blocks, 1)]
        )
        self.assertFalse(problems)
        tables = weather_damage(nodes)
        self.assertEqual(tables["wind"]["Cloth"], [5, 7, 0.2, 0.1, 3])
        self.assertEqual(tables["lightning"]["Wood"][:2], [20, 22])
        self.assertEqual(tables["meteor"]["Iron"][:2], [10, 12])

    def test_animal_sound_effects_take_precedence_over_dialogue_variants(self):
        with tempfile.TemporaryDirectory() as folder:
            root, out = Path(folder) / "retail", Path(folder) / "assets"
            out.mkdir()
            for directory in ("SoundEffects", "Dialogue"):
                (root / "Sound" / directory).mkdir(parents=True)
            (root / "Sound/SoundEffects/Animal_WhaleCall01.ogg").write_bytes(
                b"full call"
            )
            (root / "Sound/Dialogue/Animal_WhaleCall01.ogg").write_bytes(
                b"quiet variant"
            )
            definition = {
                "MinExtents": [-1, -1, -1],
                "MaxExtents": [1, 1, 1],
                "ShortestTimeBetweenSounds": 3,
                "LongestTimeBetweenSounds": 10,
                "Sound Distance": 400,
                "Mass": 1500,
                "MaxThrust": 40000,
                "MaxSpeed": 12,
                "RotationalFriction": 20,
                "MaxAngularAcceleration": 25,
                "Max Dive Pitch": 0.5,
                "Max Climb Pitch": 0.7,
                "Dive Time": 2.5,
                **{
                    f"Sound_{i}": "Animal_WhaleCall01" if i == 0 else ""
                    for i in range(10)
                },
            }
            mission = {"environment": {"animals": [{}], "nebulae": []}}
            with (
                patch("tools.export_environment.load_wot", return_value=[]),
                patch("tools.export_environment.flat", return_value=definition),
                patch(
                    "tools.export_environment.convert", return_value=b"converted mesh"
                ),
            ):
                export_environment(root, out, mission)
            self.assertEqual(
                (out / "sound/animal_whalecall01.ogg").read_bytes(), b"full call"
            )
            self.assertEqual(mission["environment"]["whale"]["sound_interval"], [3, 10])
            physics = mission["environment"]["whale"]["physics"]
            self.assertEqual((physics["Mass"], physics["Dive Time"]), (1500, 2.5))
            # No 'Report spotting' in the record: the lookout announces it, and the key is left out.
            self.assertNotIn("report_spotting", mission["environment"]["whale"])

    def test_report_spotting_is_written_only_when_false(self):
        from tools.export_environment import spotting

        for flag, want in ((False, {"report_spotting": False}), (True, {}), (None, {})):
            out = {}
            spotting({} if flag is None else {"Report spotting": flag}, out)
            self.assertEqual(out, want, flag)

    def test_animal_ids_groups_and_cloud_point_sets_are_preserved(self):
        mission = parse_mission("""00000000 World Rules
{
}
\tID Int 205
\tType String 'Animal_SpaceWhale'
\t00000014 State
\t{
\t\tPosition Vector3( 1.0, 2.0, 3.0 )
\t\tOrientation Matrix33( 1,0,0,0,1,0,0,0,1 )
\t}
00000003 Group
{
    Name String 'Whales 2'
    World Object IDs - Element Int 205
}
00000014 World Point Sets Vector - Element
{
    Name String 'Clarke'
    00000009 World Points - Element
    {
        World Point Magnitude Float 381.0
        00000005 World Point Basis
        {
            Position Vector3( 10.0, 20.0, 4.0 )
        }
    }
}
""")
        env = mission["environment"]
        self.assertEqual(env["animals"][0]["id"], 205)
        self.assertEqual(env["animals"][0]["group"], "Whales 2")
        self.assertEqual(env["animals"][0]["pos"], [1, 2, 3])
        self.assertEqual(
            env["point_sets"]["Clarke"], [{"pos": [10, 20, 4], "magnitude": 381}]
        )

    def test_nebula_entry_carries_its_objects_position(self):
        setup = "".join(
            f"  {k} String '{v}'\n"
            for k, v in {
                "Type": "*State Init* Setup Nebula",
                "New Nebula Name": "N",
                "Polygon Name": "P",
                "Nebula Cloud Effect Name": "Nebula",
                "Nebula Cloud Energy Drain On/Off": "TRUE",
                "Nebula Occlusion On/Off": "FALSE",
                "Solar Storm Effect Name": "EFFECT",
                "Lightning On/Off": "FALSE",
                "Rotational Winds On/Off": "FALSE",
                "Meteor Shower Effect Name": "EFFECT",
                "Meteors On/Off": "FALSE",
            }.items()
        )
        numbers = (
            "  Lightning Blast Recharge Time Float 1.0\n  Wind Magnitude Float 1.0\n"
            "  Solar Storm Wind Damage Frequency Float 1.0\n  Meteor Strike Recharge Time Float 1.0\n"
        )
        text = f"""00000000 World Rules
{{
 Rule Name String 'init'
 00000002 Action List
 {{
{setup}  World Object ID Int 9
{numbers} }}
 00000002 Action List
 {{
{setup.replace("'N'", "'Bare'")}  World Object ID Int 10
{numbers} }}
 00000002 Action List
 {{
{setup.replace("'N'", "'NoId'")}{numbers} }}
}}
\tID Int 9
\tType String 'Terrain_Nebula'
\t00000014 State
\t{{
\t\tPosition Vector3( 30.0, -40.0, 0.0 )
\t\tOrientation Matrix33( 1,0,0,0,1,0,0,0,1 )
\t}}
\tType String 'Rock'
\t00000014 State
\t{{
\t\tPosition Vector3( 7.0, 8.0, 0.0 )
\t\tOrientation Matrix33( 1,0,0,0,1,0,0,0,1 )
\t}}
"""
        n, bare, no_id = nebulae(text, "World/X.twt")
        # #976: the object's placement is the avoidance sphere; an object the map does not place, or a setup naming no
        # object, gets no pos (not the position of a placement without an ID)
        self.assertEqual(n["pos"], [30, -40, 0])
        self.assertNotIn("pos", bare)
        self.assertNotIn("pos", no_id)

    @needs_assets
    def test_mission01_environment_assets_and_retail_groups_exist(self):
        mission = json.loads((ASSETS / "maps/mission01/mission.json").read_text())
        env = mission["environment"]
        self.assertEqual([a["id"] for a in env["animals"]], [205, 206, 207, 217])
        self.assertEqual(
            [a["group"] for a in env["animals"]], ["Whales"] * 3 + ["Whales 2"]
        )
        self.assertGreater(env["point_sets"]["Clarke"][0]["magnitude"], 380)
        self.assertTrue(model_path(ASSETS, "SpaceWhale").is_file())
        self.assertTrue(model_path(ASSETS, "OvalNebula").is_file())
        for sound in env["whale"]["sounds"] + [env["nebula_sound"]]:
            self.assertTrue(list(ASSETS.glob(f"sound/*/{sound.lower()}.ogg")), sound)
