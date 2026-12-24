"""Run python3 tools/test_policy_lab.py after building policy_lab once."""
import unittest
from policy_lab import BIN, decide, run


class PolicyTests(unittest.TestCase):
    def test_brackets(self):
        for profit, due in [(-1, 0), (0, 0), (100000, 5000),
                            (500000, 65000), (600000, 90000)]:
            state = dict(firms={"x": dict(profit=profit, cash=90000, paid=0)},
                         families={"a": 600000, "b": 400000})
            self.assertEqual(decide(state), ({"x": due}, {"a": 1000, "b": 0}))

    def test_policy_and_replay(self):
        before = BIN.stat().st_mtime_ns
        base = list(run("lab", 3, lambda _: ({}, {})))
        trial = list(run("lab", 3))
        self.assertEqual(base[0]["treasury"] + trial[0]["delta"], trial[0]["treasury"])
        self.assertTrue(any(row["services"] > 0 for row in trial))
        self.assertTrue(any(row["delta"] != 0 for row in trial))
        self.assertEqual(trial, list(run("lab", 3)))
        self.assertEqual(before, BIN.stat().st_mtime_ns)


if __name__ == "__main__":
    unittest.main()
