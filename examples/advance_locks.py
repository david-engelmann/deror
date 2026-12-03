"""Book a resource ahead of time with an advance lock.

The planner books `lock_0` for epochs 1 and 2. A rival's overlapping
booking is refused. While the lock is in force, the rival's higher bid
neither takes `lock_0` nor sets its price, and once the window has
passed the lock expires and the resource goes back to ordinary bidding.
"""

from __future__ import annotations

from deror import Clearinghouse, ResourceRequest


def main() -> None:
    ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.0)
    for agent_id in ["planner", "rival"]:
        ch.register_agent(agent_id)

    lock = ch.reserve_lock("planner", "lock_0", 1, 2)
    print(f"booked lock {lock.id}: {lock.agent_id} holds {lock.resource_id} for epochs {lock.start_epoch} to {lock.end_epoch}")
    try:
        ch.reserve_lock("rival", "lock_0", 2, 3)
    except ValueError as err:
        print(f"rival booking refused: {err}")

    requests = [
        ResourceRequest("planner", ["lock_0"], bid=10.0),
        ResourceRequest("rival", ["lock_0"], bid=90.0),
    ]
    for _ in range(4):
        epoch = ch.epoch
        held = ch.lock_at("lock_0", epoch)
        result = ch.match_resources(requests, {"lock_0": 1})
        holder = held.agent_id if held else "none"
        print(f"epoch {epoch}: lock holder {holder:<7} winner {result.assignments} price {result.clearing_prices}")
        ch.advance_epoch()
    print(f"locks left: {len(ch.locks())}")


if __name__ == "__main__":
    main()
