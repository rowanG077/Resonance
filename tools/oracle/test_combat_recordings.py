"""The public fixtures must retain each independently registered observation."""
import unittest

import combat_recordings as recordings


class RecordedCasts(unittest.TestCase):
    def setUp(self):
        self.casts, self.sources, _, _ = recordings.fixtures()

    def test_equal_timings_cannot_replace_a_cast(self):
        for variant in ("live0", "live35"):
            self.casts[f"base5:138/{variant}"]["arte"] = 137
        with self.assertRaisesRegex(ValueError, "expected actor 5 arte 138 .*selector 277"):
            recordings.check_casts(self.casts.values(), self.sources)

    def test_native_selector_must_match_the_catalogue(self):
        self.sources["base5:138/live0"]["selector"] = 276
        with self.assertRaisesRegex(ValueError, "base5:138/live0 native selector"):
            recordings.check_casts(self.casts.values(), self.sources)

    def test_shared_selector_and_trace_still_require_the_saved_shortcut(self):
        cast = self.casts["base5:230/live0"]
        self.assertEqual(cast["sha256"], self.casts["base5:229/live0"]["sha256"])
        cast["arte"] = 229
        with self.assertRaisesRegex(ValueError, "expected actor 5 arte 230 .*selector 276"):
            recordings.check_casts(self.casts.values(), self.sources)

    def test_missing_effect_even_when_visit_and_effect_counts_match(self):
        barrier = self.casts.pop("barrier01")
        effect = barrier.pop("effect")
        for relocated in (False, True):
            if relocated:
                # Both return to idle at 546 and have a free slot at 545.
                self.casts["slot-review/case4-98"]["effect"] = effect
            with self.subTest(relocated=relocated):
                with self.assertRaisesRegex(ValueError, "barrier01 expected effect .*defense_up"):
                    recordings.check_casts([barrier, *self.casts.values()], self.sources)
