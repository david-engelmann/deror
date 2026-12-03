"""Clear with valuations and VCG prices, grant all-or-nothing bundles, and net multi-lock deadlocks.

`match_walrasian` takes each agent's value for each resource, finds the
assignment with the highest total value, and charges each winner the value
its win costs the others (VCG). `match_bundles` grants a set of resources
only as a whole, ranking bids by bid over the square root of the bundle
size, so a winner pays the lowest bid that would still have won.
`net_multi_deadlocks` handles agents that hold more than
one resource. `credit_yield` adds Karma to an agent that stepped aside,
capped at `max_karma`.
"""

from __future__ import annotations

from deror import BundleRequest, Clearinghouse, ValuationRequest


def main() -> None:
    ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.0, max_karma=150.0)
    for agent_id in ["a", "b", "c"]:
        ch.register_agent(agent_id)

    walras = ch.match_walrasian(
        [
            ValuationRequest("a", {"gpu_0": 40.0, "gpu_1": 32.0}),
            ValuationRequest("b", {"gpu_0": 35.0, "gpu_1": 10.0}),
            ValuationRequest("c", {"gpu_0": 20.0, "gpu_1": 25.0}),
        ],
        {"gpu_0": 1, "gpu_1": 1},
    )
    print(f"walrasian: {walras.assignments} prices {walras.clearing_prices} unmatched {walras.unmatched_agents}")

    bundles = ch.match_bundles(
        [
            BundleRequest("a", ["lock_0", "lock_1"], bid=30.0),
            BundleRequest("b", ["lock_1"], bid=20.0),
            BundleRequest("c", ["lock_2"], bid=5.0),
        ],
        {"lock_0": 1, "lock_1": 1, "lock_2": 1},
    )
    debits = {k: round(v, 2) for k, v in bundles.debits.items()}
    print(f"bundles: {bundles.granted_bundles} debits {debits} unmatched {bundles.unmatched_agents}")

    plan = ch.net_multi_deadlocks(
        holdings={"a": ["lock_0", "lock_3"], "b": ["lock_1"], "c": ["lock_2"]},
        wants={"a": "lock_1", "b": "lock_2", "c": "lock_3"},
    )
    print(f"multi-lock netting: {plan.cycle_count} cycle, {plan.agents_resolved} agents resolved, {plan.cycles}")

    print({agent: round(ch.karma_balance(agent), 2) for agent in ["a", "b", "c"]})
    ch.credit_yield("c", 80.0)
    print(f"c after an 80.0 yield credit (cap 150.0): {ch.karma_balance('c'):.2f}")


if __name__ == "__main__":
    main()
