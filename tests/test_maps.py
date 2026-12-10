import json
import unittest

from imported import ASSETS, needs_assets

from tools.export_maps import parse_tst, parse_twt, ship_name, victory_rules
from tools.wot import parse_text

TWT = """\tWorldNameID String 'IDGS_X'
\tMustAssembleFleet Bool True
\tTeam List - Size Int 1
\t00000003 Team List - Element
\t{
\t\tTeam Name ID String 'IDGS_TPTEAMNAMES_NAVY'
\t\tRace Int 0
\t\tRace Lock Bool True
\t}
\t00000032 Player
\t{
\t\tName String 'navy'
\t\tStartPoint Vector3( -1.5, 2.0, 0.000000 )
\t\tStartPointForwardVector Vector3( 0.0, 1.0, 0.0 )
\t\tRace Int 0
\t\tTeamIndex Int 0
\t\tFormationType Int 2
\t\tFlagIndex Int 0
\t\tColor Colour( 0.0, 0.0, 1.0, 1.000000 )
\t}
\tSkybox mesh name String 'skybox_09_Layer1'
\tAmbient Light Colour( 0.1, 0.2, 0.3, 1.000000 )
\tVector for roof light orientation Vector3( 0.5, 0.5, -0.7 )
\tHemispherical floor light color Colour( 0.4, 0.4, 0.8, 1.000000 )
\tHemispherical roof light color Colour( 1.0, 1.0, 1.0, 1.000000 )
\tIs Alliance Change Allowed Bool True
\tIslands Make Sounds Bool False
\tType String 'Island08'
\t00000014 State
\t{
\t\tHasState Bool False 
\t\tPosition Vector3( 729.1, 423.6, 0.000000 )
\t\tOrientation Matrix33( 1, 0, 0, 0, 1, 0, 0, 0, 1 )
\t\tPlayerIndex Int 3
"""


RULES = """\t00000010 World Rules
\t{
\t\tRule Name String 'navywin'
\t\t00000001 Condition List
\t\t{
\t\t\tType String 'Group/Unit Vital Section has >,<,= X damage'
\t\t\tGroup/Unit Name String 'Base B'
\t\t\tDamage Percent Float 1.000000
\t\t}
\t\t00000002 Action List
\t\t{
\t\t\tType String 'Team X Wins'
\t\t\tTeam Name String 'IDGS_TPTEAMNAMES_NAVY'
\t\t}
\t\t00000002 Action List
\t\t{
\t\t\tType String 'End Game'
\t\t\tWinner - Custom Message String ID String 'WON'
\t\t}
\t\tRule Name String 'setup'
\t\t00000002 Action List
\t\t{
\t\t\tType String 'Play Music Track'
\t\t}
\t}
\t00000003 Group
\t{
\t\tName String 'Base B'
\t\tWorld Object IDs - Element Int 225
\t}
"""


class MapTests(unittest.TestCase):
    def test_victory_rules_keep_only_end_rules_and_resolve_groups(self):
        v = victory_rules(parse_text(RULES)[0])
        self.assertEqual([r["name"] for r in v], ["navywin"])
        self.assertEqual(v[0]["winner"], "IDGS_TPTEAMNAMES_NAVY")
        self.assertEqual(v[0]["end"]["winner"], "WON")
        self.assertEqual(v[0]["if"][0]["objects"], [225])

    def test_victory_rules_find_one_unit_and_a_volume(self):
        text = (
            "\t00000010 World Rules\n\t{\n\t\tRule Name String 'r'\n"
            "\t\t00000001 Condition List\n\t\t{\n\t\t\tType String 'Enter Volume'\n"
            "\t\t\tGroup Name String 'Navy,RLS Mercy'\n\t\t\tVolume Name String 'safe'\n\t\t}\n"
            "\t\t00000002 Action List\n\t\t{\n\t\t\tType String 'End Game'\n\t\t}\n\t}\n"
            "\t00000003 Group\n\t{\n\t\tName String 'Navy'\n"
            "\t\tWorld Object IDs - Element Int 128\n\t\tWorld Object IDs - Element Int 129\n\t}\n"
            "\t00000002 World Polygons Vectors - Element\n\t{\n\t\tName String 'safe'\n"
            "\t\tPoints Coord ( 0.0, 0.0 )\n\t\tPoints Coord ( 10.0, 0.0 )\n\t\tPoints Coord ( 10.0, 10.0 )\n\t}\n"
        )
        c = victory_rules(parse_text(text)[0], {128: "RLS Imperial", 129: "RLS Mercy"})[
            0
        ]["if"][0]
        self.assertEqual(c["objects"], [129])
        self.assertEqual(len(c["polygon"]), 3)

    def test_twt_lighting_flags_and_player_colour(self):
        m = parse_twt(TWT)
        self.assertEqual(m["lighting"]["ambient"], [0.1, 0.2, 0.3, 1.0])
        self.assertEqual(m["lighting"]["roof_direction"], [0.5, 0.5, -0.7])
        self.assertEqual(m["lighting"]["floor"], [0.4, 0.4, 0.8, 1.0])
        self.assertTrue(m["alliance_change"])
        self.assertFalse(m["islands_make_sounds"])
        self.assertFalse(m["campaign"], "a map without IsCampaign is no campaign map")
        self.assertTrue(parse_twt("\tIsCampaign Bool True\n" + TWT)["campaign"])
        self.assertEqual(m["players"][0]["color"], [0.0, 0.0, 1.0, 1.0])

    def test_twt_alliance_pairs_by_player_name(self):
        # Two invented players and pairs: one valid, one naming a player the map does not have (a mod's dangling index).
        second = TWT.split("\t00000032 Player")[1].replace("'navy'", "'pirates'")
        pairs = """\t00000002 PlayerAllianceInfoVector - Element
\t{
\t\tPlayer0 Int 0
\t\tPlayer1 Int 1
\t}
\t00000002 PlayerAllianceInfoVector - Element
\t{
\t\tPlayer0 Int 0
\t\tPlayer1 Int 7
\t}
"""
        m = parse_twt(TWT + "\t00000032 Player" + second + pairs)
        self.assertEqual(m["alliances"], [["navy", "pirates"]])
        self.assertEqual(
            parse_twt(TWT)["alliances"], [], "a map without pairs: everyone hostile"
        )

    def test_twt(self):
        m = parse_twt(TWT)
        self.assertTrue(m["assemble"])
        self.assertEqual(m["sky"], "skybox_09_Layer1")
        self.assertEqual(m["players"][0]["start"], [-1.5, 2.0, 0.0])
        self.assertEqual(m["players"][0]["formation"], 2)
        self.assertEqual(m["objects"][0]["type"], "Island08")
        self.assertEqual(m["objects"][0]["pos"], [729.1, 423.6, 0.0])
        self.assertEqual(m["objects"][0]["player"], 3)
        self.assertEqual(
            m["teams"], [{"name_id": "IDGS_TPTEAMNAMES_NAVY", "race": 0, "lock": True}]
        )
        self.assertEqual(m["players"][0]["race"], 0)

    def test_ship_name_prefers_the_localized_string(self):
        text = {"IDGS_N": "RLS Mercy"}
        self.assertEqual(ship_name(text, ("IDGS_N", "scripted")), "RLS Mercy")
        self.assertEqual(ship_name(text, ("", "scripted")), "scripted")
        self.assertIsNone(ship_name(text, None))

    def test_setup_ship_names(self):
        twt = "\n\tID Int 7\n\tType String 'Ship_Navy_Frigate'\n\t00000014 State\n\t{\n\t\tHasState Bool False\n\t\tPosition Vector3( 1, 2, 3 )\n\t\tOrientation Matrix33( 1, 0, 0, 0, 1, 0, 0, 0, 1 )\n\t\tPlayerIndex Int 0\n\t}\n"
        twt += "Type String '*State Init* Setup Ship'\nWorld Object ID Int 7\nShip Name String 'RLS X'\nLocalized Ship Name String 'IDGS_X'\nPrimary Ship Bool True\n}"
        m = parse_twt(twt)
        self.assertEqual(
            (m["objects"][0]["id"], m["ship_names"]), (7, {7: ("IDGS_X", "RLS X")})
        )
        self.assertEqual(m["primaries"], [7])
        json.dumps(m)  # export_campaign writes the parse result as is

    def test_tst(self):
        els = parse_tst(
            "ScreenElementType Int 1\nImplName String 'Quit'\nEnabled Bool True\nReferenceArea Rect( 1, 2, 3, 4 )\t# l,t,r,b\nText String 'IDGS_Q'\n"
        )
        self.assertEqual(
            els,
            [{"impl": "Quit", "enabled": True, "rect": [1, 2, 3, 4], "text": "IDGS_Q"}],
        )


# The network play screens (#750 phase 4 H) and controls each must have.
NETWORK_SCREENS = {
    "multiplayer_lan_screen": [
        "Lists Available Games To Join",
        "Refresh List Of Available Games",
        "Open Create Network Game Screen",
    ],
    "create_network_game_screen": [
        "Multiplayer Game Name Text Entry",
        "List World Files",
        "Open Next Arrow Button",
    ],
    "host_game_lobby": [
        "Lobby Player List Button",
        "Lobby Chat Text Entry",
        "Player Ready Button",
        "Open Next Screen Button",
    ],
    "join_game_lobby": [
        "Lobby Player List Button",
        "Lobby Chat Scrollable List",
        "Player Ready Button",
    ],
    "waiting_for_players_screen": [
        "Waiting For Players Button",
        "Loading Bar Button",
    ],
    "connection_failed_different_versions_screen": ["Open Dialog Previous Button"],
    "connection_failed_game_started": ["Open Dialog Previous Button"],
    "connection_failed_game_full_screen": ["Open Dialog Previous Button"],
    "connection_failed_bad_game_data_screen": ["Open Dialog Previous Button"],
    "connection_lost_screen": ["Open Dialog Previous Button"],
    "connection_lost_kicked_screen": ["Open Dialog Previous Button"],
    "error_no_lan_connection": ["Open Dialog Previous Button"],
}


@needs_assets
class NetworkScreens(unittest.TestCase):
    """The network play screens (#750 phase 4 H) are exported with the other menu layouts."""

    def test_each_screen_has_its_controls_and_their_strings(self):
        strings = json.loads((ASSETS / "menu" / "strings.json").read_text("utf-8"))
        for name, controls in NETWORK_SCREENS.items():
            with self.subTest(name):
                path = ASSETS / "menu" / f"{name}.json"
                if not path.exists():
                    self.skipTest("imported before the network screens: re-import")
                els = json.loads(path.read_text("utf-8"))
                impls = {e.get("impl") for e in els}
                self.assertFalse(set(controls) - impls)
                # Every label's text is exported, except the original's online update notice.
                texts = {e["text"] for e in els if e.get("text", "").startswith("IDGS")}
                self.assertFalse(
                    texts - set(strings) - {"IDGS_APP_UPDATE_AVAILABLE_00"}
                )


if __name__ == "__main__":
    unittest.main()


class TileSeams(unittest.TestCase):
    def test_transparent_tile_border_inside_an_image_is_filled(self):
        import numpy as np
        from PIL import Image

        from tools.export_maps import fill_seams

        a = np.zeros((4, 8, 4), np.uint8)
        a[..., :] = (10, 20, 30, 255)
        a[:, 3, 3] = (
            0  # left tile's last column (tile width 4) is transparent, as in the retail tiles
        )
        a[0, :, 3] = (
            0  # a genuinely transparent row along the image edge stays transparent
        )
        out = np.array(fill_seams(Image.fromarray(a), [4], []))
        self.assertTrue((out[1:, 3] == (10, 20, 30, 255)).all())
        self.assertTrue((out[0, :, 3] == 0).all())
