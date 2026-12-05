import json
import shutil
import unittest
from unittest import mock

from tools import package_release
from tools.paths import REPO


@unittest.skipUnless(shutil.which("cargo"), "needs cargo")
class ThirdPartyNotices(unittest.TestCase):
    def test_lists_crates_and_python_and_shares_texts(self):
        # The importer's packages are only installed for packaging (requirements-release.txt).
        with mock.patch.object(package_release, "BUNDLED_PYTHON", []):
            text = package_release.third_party_notices()
        self.assertIn("\nbevy 0.", text)
        self.assertIn("\nPython 3.", text)
        self.assertNotIn("\nopenprocyon ", text)
        # Crates sharing a licence text get it once (Apache-2.0 copies that differ in more than whitespace stay separate).
        apache = text.count(
            "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"
        )
        self.assertLess(apache, text.count("Apache-2.0\n") // 2)


class DefaultRelay(unittest.TestCase):
    """#833 phase D: the default relay ships as release.json beside the game, never in its code."""

    def test_release_json_is_what_the_game_reads(self):
        doc = json.loads(package_release.release_json("relay.example.org:47625"))
        self.assertEqual(doc, {"relay": "relay.example.org:47625"})
        self.assertEqual(package_release.RELEASE_FILE, "release.json")

    def test_play_txt_names_the_relay_and_what_it_keeps(self):
        text = package_release.INTERNET.format(
            relay="relay.example.org:47625", repo=package_release.REPO_URL
        )
        self.assertIn("relay.example.org:47625", text)
        self.assertIn("docs/relay-data.md", text)
        self.assertIn("Display Options", text)

    def test_the_release_workflow_gives_the_projects_relay(self):
        workflow = (REPO / ".github/workflows/release.yml").read_text(encoding="utf-8")
        self.assertIn("--relay relay.openprocyon.com:47625", workflow)


if __name__ == "__main__":
    unittest.main()
