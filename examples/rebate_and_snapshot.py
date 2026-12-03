"""Where the clearing debits go, and saving the ledger.

Three agents bid for two resources, as in the quickstart, and a fourth agent
is registered but does not bid. The same match runs three times:

- without a rebate, so the winners' debits leave the ledger,
- with `rebate_debits=True`, so the debits are split equally among the
  registered agents that won nothing, including the one that did not bid,
- with a rebate and `max_karma=110`, so a share that would push a balance
  above the cap is cut at the cap.

Then the rebating ledger books an advance lock, is saved with `to_bytes`
and `pickle`, and both copies are checked against the original.
"""

from __future__ import annotations

import pickle

from deror import Clearinghouse, ResourceRequest

AGENTS = ["urg_01", "bg_01", "bg_02", "idle_01"]


def run(label: str, rebate: bool, max_karma: float) -> Clearinghouse:
    ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=max_karma, rebate_debits=rebate)
    for aid in AGENTS:
        ch.register_agent(aid)
    res = ch.match_resources(
        requests=[
            ResourceRequest("urg_01", ["rev_0", "lock_0"], 65.0),
            ResourceRequest("bg_01", ["rev_0", "lock_0"], 25.0),
            ResourceRequest("bg_02", ["lock_0"], 18.0),
        ],
        capacities={"rev_0": 1, "lock_0": 1},
    )
    balances = {aid: ch.karma_balance(aid) for aid in AGENTS}
    print(f"{label}")
    print(f"  assignments {res.assignments}  debits {res.debits}")
    print(f"  balances {balances}  total {sum(balances.values()):.1f}")
    return ch


def main() -> None:
    run("no rebate", rebate=False, max_karma=500.0)
    ch = run("rebate", rebate=True, max_karma=500.0)
    run("rebate, max_karma 110", rebate=True, max_karma=110.0)

    lock = ch.reserve_lock("bg_02", "lock_0", start_epoch=2, end_epoch=4)
    data = ch.to_bytes()
    copies = {"from_bytes": Clearinghouse.from_bytes(data), "pickle": pickle.loads(pickle.dumps(ch))}
    print(f"snapshot: {len(data)} bytes, lock {lock.id} on {lock.resource_id} for epochs {lock.start_epoch} to {lock.end_epoch}")
    for name, copy in copies.items():
        same = all(copy.karma_balance(a) == ch.karma_balance(a) for a in AGENTS)
        held = copy.lock_at("lock_0", 3)
        print(
            f"  {name:<10} balances match {same}, rebate_debits {copy.rebate_debits}, "
            f"max_karma {copy.max_karma}, lock at epoch 3 held by {held.agent_id if held else None}"
        )


if __name__ == "__main__":
    main()
