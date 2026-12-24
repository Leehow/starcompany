"""Optional wrapper parity check after a release build."""
import unittest
from policy_lab import run


class PolicyTests(unittest.TestCase):
    def test_replay(self):
        trial = list(run("lab", 3))
        self.assertTrue(any(row["services"] > 0 for row in trial))
        self.assertTrue(any(row["delta"] != 0 for row in trial))
        self.assertEqual(trial, list(run("lab", 3)))


if __name__ == "__main__":
    unittest.main()
