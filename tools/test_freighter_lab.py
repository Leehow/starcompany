from dataclasses import replace
import unittest
from freighter_lab import DESIGNS, Vessel, trial


class TestFreighters(unittest.TestCase):
    def test_design(self):
        small, medium, large = DESIGNS
        for design in DESIGNS:
            load = design.cargo
            _, limit = design.specs(load)
            self.assertIsNotNone(design.voyage(limit, load))
            self.assertIsNone(design.voyage(limit + 1, load))
            self.assertIsNone(design.voyage(limit, load, refuel=False))
            self.assertIsNone(design.voyage(None, load))
        self.assertEqual(large.voyage(25, 1800), (93, 170))
        self.assertEqual(trial(large, 25), (2, 3600))
        self.assertEqual(trial(large, 25, 92), (0, 0))
        self.assertIsNone(small.voyage(25, 100))
        for load in range(1, small.cargo + 1):
            self.assertIsNone(small.voyage(9, load))
        self.assertIsNone(medium.voyage(19, 1))
        self.assertIsNotNone(large.voyage(25, 1800))
        self.assertLess(large.specs(1800)[0], medium.specs(400)[0])
        self.assertGreater(replace(large, thrust=30000).specs(1800)[0], large.specs(1800)[0])

    def test_one_ship(self):
        ship = Vessel(DESIGNS[0])
        self.assertIsNone(ship.dispatch(0, 7, 100, 100, open_market=False))
        self.assertIsNone(ship.dispatch(0, 7, 100, 0, open_market=True))
        self.assertEqual(ship.dispatch(0, 7, 60, 80, open_market=True)[1], 60)
        self.assertIsNone(ship.dispatch(ship.available - 1, 7, 30, 20, open_market=True))
        self.assertEqual(ship.dispatch(ship.available, 7, 30, 20, open_market=True)[1], 20)


if __name__ == "__main__":
    unittest.main()
