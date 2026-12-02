import unittest

from tools.autoplay import summarise

LOG = """INFO openprocyon: profile real=5.0 mission=4.0 objective=None ended=false frame_ms=16.20 entities=900 ships=5 rocks=0 effects=3 particles=40 mesh_assets=10 audio=1
INFO openprocyon: profile real=10.0 mission=40.0 objective=Some(1) ended=false frame_ms=31.50 entities=1200 ships=5 rocks=0 effects=9 particles=25 mesh_assets=10 audio=2
INFO openprocyon::smoke: autoplay end outcome="time limit" time=3601 never_fired=["Objective 5 (Dock)", "Say \\"hi\\""]
"""


class Summarise(unittest.TestCase):
    def test_outcome_peaks_and_rules_that_never_fired(self):
        self.assertEqual(summarise(LOG, 0), ("time limit", "3601", [31.5, 1200, 40], 2))

    def test_panic_and_crash_without_end_line(self):
        self.assertEqual(
            summarise("thread 'main' panicked at src/x.rs:1", 101)[0], "PANIC"
        )
        self.assertEqual(
            summarise("", "timeout"), ("exit timeout", "?", [0.0, 0, 0], "?")
        )


if __name__ == "__main__":
    unittest.main()


class AssetsEnv(unittest.TestCase):
    def test_each_run_builds_its_own_overlay(self):
        """The default overlay sits next to the assets; two runs at once (a host and a joiner, or two worktrees on the main import)
        must not rebuild each other's tree (#792), so each run's lives in its own scratch folder. A caller's choice wins."""
        import os
        from pathlib import Path
        from unittest import mock

        from tools import rungame

        with mock.patch.dict(os.environ, {}, clear=False):
            os.environ.pop("PROCYON_OVERLAY", None)
            a, b = rungame.assets_env("/tmp/run-a"), rungame.assets_env("/tmp/run-b")
        self.assertEqual(a["PROCYON_OVERLAY"], str(Path("/tmp/run-a") / "overlay"))
        self.assertNotEqual(a["PROCYON_OVERLAY"], b["PROCYON_OVERLAY"])
        with mock.patch.dict(os.environ, {"PROCYON_OVERLAY": "/x/mine"}):
            self.assertEqual(
                rungame.assets_env("/tmp/run-a")["PROCYON_OVERLAY"], "/x/mine"
            )
