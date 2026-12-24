"""Run after the Rust policy_lab example. Independent shipping trials on measured capital routes.
Usage: python3 tools/freighter_lab.py < routes.jsonl
Each row is an alternative assignment of ONE ship, not simultaneous exports.
Units: one cargo unit has one mass unit. Time is in game days.
"""
from dataclasses import dataclass
from math import ceil, log1p
import csv
import json
import sys


@dataclass(frozen=True)
class Design:
    name: str
    dry: int
    cargo: int
    fuel: int
    thrust: int
    exhaust_milli: int
    certified_hops: int  # independent of cargo, limited by endurance equipment
    price: int  # experimental procurement budget

    def specs(self, load):
        if not 0 < load <= self.cargo:
            raise ValueError("invalid payload")
        mass = self.dry + load
        accel = min(16000, max(1200, round(self.thrust * 1000 / (mass + self.fuel))))
        days = max(2, 8 - accel // 2000)
        dv = round(self.exhaust_milli * log1p(self.fuel / mass))
        return days, min(self.certified_hops, dv * 9 // (550 * 10))

    def voyage(self, hops, load, port_rate=200, refuel=True):
        if hops is None:
            return None
        if hops < 1 or port_rate <= 0:
            raise ValueError("invalid route or port")
        days, reach = self.specs(load)
        # Conservative full outbound mass for both legs. Refuel at destination
        # only when explicitly available. No fractional trips or early delivery.
        if hops * (1 if refuel else 2) > reach:
            return None
        handling = ceil(load / port_rate)
        delivered = hops * days + 2 * handling
        return delivered, delivered + hops * days + 2


DESIGNS = (
    Design("雨燕 S", 180, 100, 120, 2600, 14500, 8, 1200),
    Design("信天翁 M", 480, 400, 600, 12500, 20000, 18, 4200),
    Design("远鲸 L", 1700, 1800, 3500, 73500, 26500, 32, 18000),
)


@dataclass
class Vessel:
    design: Design
    available: int = 0

    def dispatch(self, day, hops, demand, stock, *, open_market, refuel=True):
        if not open_market or day < self.available:
            return None
        load = min(demand, stock, self.design.cargo)
        if load <= 0:
            return None
        trip = self.design.voyage(hops, load, refuel=refuel)
        if not trip:
            return None
        arrival, cycle = trip
        self.available = day + cycle
        return day + arrival, load


def trial(ship, hops, horizon=360):
    vessel = Vessel(ship)
    arrivals = []
    while vessel.available < horizon:
        order = vessel.dispatch(vessel.available, hops, ship.cargo, ship.cargo, open_market=True)
        if not order or order[0] > horizon:
            break
        arrivals.append(order)
    return len(arrivals), sum(load for _, load in arrivals)


if __name__ == "__main__":
    snapshot = json.loads(sys.stdin.readline())
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow("origin destination hops treaty design price payload days_per_hop range_hops delivery_days cycle_days potential_arrivals_360d potential_cargo_360d".split())
    for a, b, hops, treaty, _ in snapshot["audit"]["routes"]:
        for ship in DESIGNS:
            trip = ship.voyage(hops, ship.cargo)
            writer.writerow([a, b, hops, treaty, ship.name, ship.price, ship.cargo,
                             *ship.specs(ship.cargo), *(trip or ("", "")), *trial(ship, hops)])
