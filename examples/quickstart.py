"""30-second quickstart for `deror`."""

from __future__ import annotations

from deror import Clearinghouse, ResourceRequest


def main() -> None:
    ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0)
    for aid in ["urg_01", "bg_01", "bg_02"]:
        ch.register_agent(aid)

    res = ch.match_resources(
        requests=[
            ResourceRequest("urg_01", ["rev_0", "lock_0"], 65.0),
            ResourceRequest("bg_01", ["rev_0", "lock_0"], 25.0),
            ResourceRequest("bg_02", ["lock_0"], 18.0),
        ],
        capacities={"rev_0": 1, "lock_0": 1},
    )
    print("Assignments    :", res.assignments)
    print("Clearing prices:", res.clearing_prices)
    print("Unmatched      :", res.unmatched_agents)

    plan = ch.net_deadlocks(
        holdings={"urg_01": "lock_0", "bg_01": "lock_1", "bg_02": "lock_2"},
        wants={"urg_01": "lock_1", "bg_01": "lock_2", "bg_02": "lock_0"},
    )
    print(f"Netted {plan.agents_resolved} agents in {plan.cycle_count} cycle(s): {plan.cycles}")

    ch.advance_epoch()
    jub = ch.proclaim_jubilee(mode="progressive_haircut", cap=80.0, haircut_rate=0.5)
    print(f"Jubilee erased {jub.karma_erased:.2f} Karma")


if __name__ == "__main__":
    main()
