"""Run with python3 -m unittest discover -s tools -p 'test_compare_search.py'."""
import json
import os
import sys
import tempfile
import unittest
from unittest.mock import patch

import compare_search as cs

B2_TOP = next(p for p in cs.P if p[2] == "b2_top")
B2_HIGH = next(p for p in cs.P if p[2] == "b2_high")


def preset(yield_lines, b2_top="3.9e-7", b2_high="1.0e-7"):
    return f"[losses]\nb2_top = {b2_top}\nb2_high = {b2_high}\n[soundboard]\n{yield_lines}\n"


HEARD = "bridge_yield = true\nyield_conductance = 2.0e-3\nyield_corner = 3000.0"
NONE = {
    "absent": "",
    "off": HEARD.replace("true", "false"),
    "no conductance": HEARD.replace("2.0e-3", "0.0"),
    "weaker": HEARD.replace("2.0e-3", "1.0e-3"),
    "default conductance": "bridge_yield = true",
    "higher corner": HEARD.replace("3000.0", "9000.0"),
}


class Floors(unittest.TestCase):
    def test_the_lower_losses_need_the_yield_they_were_heard_with(self):
        self.assertEqual(cs.bounds(preset(HEARD), B2_TOP)[0], 3.0e-7)
        self.assertEqual(cs.bounds(preset(HEARD), B2_HIGH)[0], 1.5e-7)
        for name, lines in NONE.items():
            with self.subTest(name):
                self.assertEqual(cs.bounds(preset(lines), B2_TOP)[0], 3.9e-7)
                self.assertEqual(cs.bounds(preset(lines), B2_HIGH)[0], 1e-8)

    def test_a_start_is_brought_to_its_own_floor(self):
        with patch.object(cs, "log"), patch.object(cs, "c8_off", return_value=""), patch.object(cs, "P", [B2_TOP, B2_HIGH]):
            low = cs.within(preset("", b2_top="3.0e-7"))
            self.assertEqual((cs.get(low, B2_TOP), cs.get(low, B2_HIGH)), (3.9e-7, 1.0e-7))
            kept = cs.within(preset(HEARD, b2_top="3.0e-7", b2_high="1.5e-7"))
            self.assertEqual((cs.get(kept, B2_TOP), cs.get(kept, B2_HIGH)), (3.0e-7, 1.5e-7))

    def test_the_floors_hold_after_the_sustain_control(self):
        for sustain in (0.2, 1.0, 4.0, -0.5):
            played = 3.0 ** -min(max(sustain, -1.0), 1.0)
            macro = f"[macros]\nsustain = {sustain}\n"
            for lines, top, high in ((HEARD, 3.0e-7, 1.5e-7), ("", 3.9e-7, 1e-8)):
                with self.subTest(sustain=sustain, lines=lines):
                    text = preset(lines, b2_top="1.2e-6") + macro
                    for p, floor in ((B2_TOP, top), (B2_HIGH, high)):
                        lo = played * cs.bounds(text, p)[0]
                        self.assertGreaterEqual(lo, floor * (1 - 1e-9))
                        self.assertLess(lo, floor + 2e-10)
                    # A fresh start, then a resumed one (whose first score is the
                    # checkpoint's own), each followed by its trials.
                    low = preset(lines, b2_top="1.0e-7") + macro
                    seen = self.search(low) + self.search(text, resumed=low)[1:]
                    self.assertGreater(len(seen), 2)
                    self.assertGreaterEqual(played * min(seen), top * (1 - 1e-9))

    def test_the_file_may_be_written_by_hand(self):
        off = HEARD.replace("true", "false")
        by_hand = {
            "a comment after the header": preset(off, b2_top="3.0e-7").replace("[losses]", "[losses] # strings"),
            "spaces in the header": preset(off, b2_top="3.0e-7").replace("[losses]", " [ losses ]"),
            "indented keys": preset(off, b2_top="3.0e-7").replace("b2_top", "  b2_top").replace("yield_corner", "\tyield_corner"),
            "an indented corner": preset(HEARD.replace("yield_corner = 3000.0", "  yield_corner = 9000.0"), b2_top="3.0e-7"),
        }
        for name, text in by_hand.items():
            with self.subTest(name):
                self.assertGreaterEqual(min(self.search(text)), 3.9e-7)
                self.assertGreaterEqual(min(self.search(preset(""), resumed=text)[1:]), 3.9e-7)
        commented = preset(HEARD, b2_high="1.5e-7").replace("[soundboard]", "[soundboard] # board")
        self.assertEqual(cs.bounds(commented, B2_HIGH)[0], 1.5e-7)

    def test_what_it_cannot_change_stops_it_before_any_score(self):
        rest = "\n[soundboard]\nbridge_yield = false\n"
        for text in ("losses.b2_top = 3.0e-7" + rest, "losses = { b2_top = 3.0e-7 }" + rest, '[losses]\n"b2_top" = 3.0e-7' + rest):
            with self.subTest(text), patch.object(cs, "evaluate") as evaluate, patch.object(cs, "log"), \
                 patch.object(cs, "c8_off", return_value=""), patch.object(cs, "P", [B2_TOP]):
                with self.assertRaises(SystemExit):
                    cs.within(text)
                evaluate.assert_not_called()

    def test_the_shipped_preset_can_be_searched(self):
        with open(cs.PRESET) as f:
            text = f.read()
        with patch.object(cs, "log"), patch.object(cs, "c8_off", return_value=""):
            self.assertEqual(cs.within(text), text)

    def search(self, text, resumed=None):
        """Every b2_top the search scores, each trial better than the last."""
        seen = []

        def evaluate(t):
            seen.append(cs.get(t, B2_TOP))
            return {"off": 1000 - 10 * len(seen), "mean": 1.0, "measures": {}, "band": ["x"], "measure_version": 1}

        names = ("PRESET", "WITHOUT", "BEST", "STATE", "LOG", "TRIAL", "OUT")
        saved = {n: getattr(cs, n) for n in names}
        try:
            with tempfile.TemporaryDirectory() as d:
                start = os.path.join(d, "start.toml")
                with open(start, "w") as f:
                    f.write(text)
                if resumed is not None:
                    with open(os.path.join(d, "best.toml"), "w") as f:
                        f.write(resumed)
                    st = {"off": 1000, "mean": 1.0, "base_off": 1000, "base_mean": 1.0, "pass": 1, "next": 0, "scale": 1.0, "kept": [],
                          "kept_this_pass": 0, "trials": 0, "version": 1, "band": ["x"], "preset": start, "preset_sha256": cs.digest(start)}
                    with open(os.path.join(d, "state.json"), "w") as f:
                        json.dump(st, f)
                with patch.object(cs, "log"), patch.object(cs, "c8_off", return_value=""), patch.object(cs, "P", [B2_TOP]), \
                     patch.object(cs, "evaluate", evaluate), patch.object(sys, "argv", ["x", "--preset", start, "--work", d]):
                    cs.main()
        finally:
            for n, v in saved.items():
                setattr(cs, n, v)
        return seen

    def test_no_trial_goes_under_the_floor(self):
        for name, lines in NONE.items():
            with self.subTest(name):
                self.assertGreaterEqual(min(self.search(preset(lines, b2_top="4.2e-7"))), 3.9e-7)
        self.assertGreaterEqual(min(self.search(preset(HEARD, b2_top="3.2e-7"))), 3.0e-7)

    def test_a_resumed_search_goes_back_over_the_floor(self):
        # (The first score is the checkpoint's own, read before the bounds.)
        seen = self.search(preset(""), resumed=preset("", b2_top="3.12e-7"))
        self.assertEqual(seen[0], 3.12e-7)
        self.assertGreater(len(seen), 1)
        self.assertGreaterEqual(min(seen[1:]), 3.9e-7)


if __name__ == "__main__":
    unittest.main()
