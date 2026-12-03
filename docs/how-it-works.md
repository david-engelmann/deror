# How deror works, with numbers

This page works the README quickstart by hand, step by step. Each agent starts with 100 karma, demurrage is 5% per epoch and the cap is 500. The Python block at the end of the page prints each result. The code is in [`crates/deror/src/lib.rs`](../crates/deror/src/lib.rs).

## Matching by deferred acceptance

Three agents bid karma for two resources, each with capacity 1. A request lists resources in order of preference.

| Agent | Bid | Preference order |
| :--- | ---: | :--- |
| `urg_01` | 65 | `rev_0`, then `lock_0` |
| `bg_01` | 25 | `rev_0`, then `lock_0` |
| `bg_02` | 18 | `lock_0` |

Each resource ranks proposers by bid, highest first, with ties broken by agent id.

1. `urg_01` and `bg_01` both propose to `rev_0`, and `bg_02` proposes to `lock_0`. `rev_0` holds `urg_01` (65) and rejects `bg_01` (25). `lock_0` holds `bg_02` for now.
2. `bg_01` proposes to its next choice, `lock_0`. `lock_0` now holds `bg_01` (25) and rejects `bg_02` (18). `bg_02` has no choices left.
3. No one else is rejected, so the match is final. `urg_01` gets `rev_0` and `bg_01` gets `lock_0`.

## Threshold debits

Each winner pays the highest bid its resource rejected, not its own bid.

- `rev_0` rejected 25, so `urg_01` pays 25 even though it bid 65.
- `lock_0` rejected 18, so `bg_01` pays 18 even though it bid 25.
- `bg_02` won nothing and pays nothing.

Balances become 100 - 25 = 75, 100 - 18 = 82 and 100. A resource that rejects no one has a price of 0. The debit is never more than the winner's bid, and a bid above the bidder's balance is refused with an error, so balances never go negative.

## Netting a deadlock

Next, each agent holds one lock and wants the lock another agent holds.

- `urg_01` holds `lock_0` and wants `lock_1`, which `bg_01` holds.
- `bg_01` holds `lock_1` and wants `lock_2`, which `bg_02` holds.
- `bg_02` holds `lock_2` and wants `lock_0`, which `urg_01` holds.

The wait-for edges form one cycle through all three agents. `net_deadlocks` returns it as a single swap where each agent releases what it holds and takes what it wants, so 3 agents are resolved at once. Netting moves no karma.

## Demurrage, a yield credit and a jubilee

`advance_epoch` multiplies every balance by 1 - 0.05 = 0.95.

- 75 x 0.95 = 71.25
- 82 x 0.95 = 77.90
- 100 x 0.95 = 95.00

`credit_yield` adds karma for cooperating, up to the cap of 500. A credit of 80 takes `bg_02` from 95 to 175.

`proclaim_jubilee` in `progressive_haircut` mode with cap 150 and haircut rate 0.5 keeps each balance up to 150 and halves the part above it. `bg_02` becomes 150 + (175 - 150) x 0.5 = 162.5, so 12.5 karma is erased. The other two balances are below 150 and do not change.

## Check it yourself

With the environment from the README's [Python build](../README.md#python-build-from-source) active, this block prints each result above.

```python
from deror import Clearinghouse, ResourceRequest

ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0)
agents = ["urg_01", "bg_01", "bg_02"]
for agent_id in agents:
    ch.register_agent(agent_id)

matched = ch.match_resources(
    requests=[
        ResourceRequest("urg_01", ["rev_0", "lock_0"], bid=65.0),
        ResourceRequest("bg_01", ["rev_0", "lock_0"], bid=25.0),
        ResourceRequest("bg_02", ["lock_0"], bid=18.0),
    ],
    capacities={"rev_0": 1, "lock_0": 1},
)
print(matched.assignments, matched.clearing_prices, matched.debits)
print("after debits", [ch.karma_balance(a) for a in agents])

plan = ch.net_deadlocks(
    holdings={"urg_01": "lock_0", "bg_01": "lock_1", "bg_02": "lock_2"},
    wants={"urg_01": "lock_1", "bg_01": "lock_2", "bg_02": "lock_0"},
)
print(plan.cycle_count, plan.agents_resolved, plan.cycles)

ch.advance_epoch()
print("after demurrage", [round(ch.karma_balance(a), 2) for a in agents])

print("bg_02 after an 80.0 yield credit", round(ch.credit_yield("bg_02", 80.0), 2))
report = ch.proclaim_jubilee(mode="progressive_haircut", cap=150.0, haircut_rate=0.5)
print("after the jubilee", [round(ch.karma_balance(a), 2) for a in agents], "erased", round(report.karma_erased, 2))
```

Output:

```text
{'bg_01': 'lock_0', 'urg_01': 'rev_0'} {'lock_0': 18.0, 'rev_0': 25.0} {'bg_01': 18.0, 'urg_01': 25.0}
after debits [75.0, 82.0, 100.0]
1 3 [[('bg_01', 'lock_1', 'lock_2'), ('bg_02', 'lock_2', 'lock_0'), ('urg_01', 'lock_0', 'lock_1')]]
after demurrage [71.25, 77.9, 95.0]
bg_02 after an 80.0 yield credit 175.0
after the jubilee [71.25, 77.9, 162.5] erased 12.5
```
