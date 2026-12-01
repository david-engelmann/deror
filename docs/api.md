# deror API reference

All items live in [`crates/deror/src/lib.rs`](../crates/deror/src/lib.rs). Every fallible call returns `Result<_, DerorError>`, and the Python bindings raise `ValueError` with the same message. Python names and argument order match the Rust ones, and the defaults below are the Python keyword defaults from [`__init__.pyi`](../crates/deror-py/python/deror/__init__.pyi).

## Clearinghouse and ledger

### `Clearinghouse::new(initial_karma, demurrage_rate, max_karma)`

Creates an empty ledger. `initial_karma` must be finite and `>= 0`, `demurrage_rate` must be in `[0, 1)`, and `max_karma` must be finite, `> 0` and at least `initial_karma`. Debits are burned.

### `Clearinghouse::with_rebate(initial_karma, demurrage_rate, max_karma, rebate_debits)`

Same as `new`. When `rebate_debits` is `true`, the Karma collected by each matching call is split equally among the registered agents that won nothing in that call, capped at `max_karma`.

In Python both constructors are `Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0, rebate_debits=False)`.

### Ledger methods

| Method | What it does |
| :--- | :--- |
| `register_agent(agent_id)` | Adds an agent with `initial_karma`. Empty or duplicate ids are errors. |
| `karma_balance(agent_id)` | Returns the current balance. Unknown ids are errors. |
| `credit_yield(agent_id, amount)` | Adds `amount` (finite, `>= 0`) to the balance, capped at `max_karma`, and returns the new balance. |
| `advance_epoch()` | Multiplies every balance by `1 - demurrage_rate`, drops lock reservations whose window has ended, and returns the new epoch number. |
| `initial_karma()`, `demurrage_rate()`, `max_karma()`, `rebate_debits()`, `epoch()` | Read the settings and the epoch counter. These are properties in Python. |

## Matching

All three matching calls take a `capacities` map from resource id to the number of agents it can serve. Every request is validated before any balance changes. An agent may submit only one request per call, must be registered, and may not bid more than its balance. Every resource it names must appear in `capacities`. In Python, a negative capacity raises `ValueError`.

### `ResourceRequest::new(agent_id, preferences, bid)`

Ranked list of resources the agent would accept, best first, with one Karma bid. `bid` must be finite and `>= 0`, and `preferences` may not repeat a resource.

### `match_resources(requests, capacities)`

Agent-proposing deferred acceptance. Each resource ranks proposers by bid, highest first, with ties going to the lower `agent_id`. When the run settles, each resource's clearing price is the highest bid it rejected, or `0.0` if it rejected none, and every agent holding that resource is debited that price. A resource with capacity `0` rejects every proposer, and those bids still set its price. In Python, each request may also be a dict with keys `agent_id`, `preferences` and `bid`.

### `ValuationRequest::new(agent_id, valuations)`

Map from resource id to how much Karma the agent would pay for it. Values must be finite and `>= 0`. In `match_walrasian`, each value must also be at most the agent's balance.

### `match_walrasian(requests, capacities)`

Unit-demand assignment that maximizes total valuation, solved exactly with the Hungarian method. Each winner is debited its VCG price, the welfare the others lose because it takes part, which is between `0` and its own valuation. An agent assigned a resource it values at `0` is reported as unmatched. A resource's clearing price is the highest debit charged on it.

Both `match_resources` and `match_walrasian` return a `MatchResult` with `assignments` (agent to resource), `unmatched_agents`, `clearing_prices` (resource to price) and `debits` (agent to Karma charged).

### `BundleRequest::new(agent_id, resources, bid)`

A set of resources the agent needs all at once, with one bid. The set may not be empty or repeat a resource.

### `match_bundles(requests, capacities)`

Requests are sorted by `bid / sqrt(number of resources)`, highest first, with ties going to the lower `agent_id`, and each is granted when every resource it names still has a free unit. Each winner is debited the lowest bid that would still have won, found by rerunning the order without it, and never more than its own bid. `BundleMatchResult` fields are `granted_bundles` (agent to sorted resource list), `unmatched_agents`, `debits` and `resource_utilization` (resource to units granted).

## Deadlock netting

### `net_deadlocks(holdings, wants)`

`holdings` maps each agent to the one resource it holds, and `wants` maps each agent to the resource it is waiting for. Agents do not need to be registered.

### `net_multi_deadlocks(holdings, wants)`

Same as `net_deadlocks`, but each agent may hold several resources.

Both build a wait-for graph with an edge from `a` to `b` when `a` holds at least one resource and `b` holds the resource `a` wants. They split it into strongly connected components with Tarjan's algorithm, list the elementary cycles in each component (at most 2,000 per component), and choose vertex-disjoint cycles that resolve the most agents, breaking ties by higher total Karma. The choice is a branch-and-bound search capped at 15,000 steps per component, and the best set found is returned. `NettingPlan` fields are `cycles` and `agents_resolved`. Each cycle is a list of `SwapStep` values with `agent_id`, `release_resource` and `acquire_resource`. In Python each step is a tuple `(agent_id, release_resource, acquire_resource)`, and `cycle_count` gives the number of cycles.

## Jubilee

### `proclaim_jubilee(mode, cap, haircut_rate)`

`JubileeMode::ResetToBaseline` (Python `"reset_to_baseline"`) sets every balance to `initial_karma` and ignores `cap` and `haircut_rate`. `JubileeMode::ProgressiveHaircut` (Python `"progressive_haircut"`) keeps each balance up to `cap` and removes `haircut_rate` of the part above it. That mode needs `cap` to be finite and `>= 0`, and `haircut_rate` to be in `[0, 1]`. Python defaults are `mode="reset_to_baseline"`, `cap=None`, `haircut_rate=0.5`.

`JubileeReport` fields are `mode`, `agents_affected`, `total_karma_before`, `total_karma_after` and `karma_erased` (before minus after, negative when a reset raises balances).

## Advance locks

### `reserve_lock(agent_id, resource_id, start_epoch, end_epoch)`

Books `resource_id` for one registered agent over the epochs `start_epoch` to `end_epoch`, both included, and returns a `LockReservation` with `id`, `agent_id`, `resource_id`, `start_epoch` and `end_epoch`. `covers(epoch)` tells whether the window includes an epoch. Errors are an empty agent or resource id, an unknown agent, `end_epoch` before `start_epoch`, a window that starts before the current epoch (`InvalidLockWindow`), and a window that overlaps any existing lock on the same resource (`LockConflict`, naming the holder and its window). Locks cost no Karma.

While a lock covers the current epoch, `match_resources`, `match_walrasian` and `match_bundles` treat other agents' bids for that resource as ineligible, so those bids neither win it nor set its price.

### Lock queries

| Method | What it returns |
| :--- | :--- |
| `cancel_lock(lock_id)` | Removes the reservation and returns it. An unknown id is `UnknownLock`. |
| `locks()` | Every live reservation, in booking order |
| `lock_at(resource_id, epoch)` | The reservation covering that resource at that epoch, if any |
| `active_locks(epoch)` | Every reservation covering that epoch |
| `locks_for_agent(agent_id)` | Every reservation held by that agent |

## Snapshots

`to_bytes()` writes the settings, epoch, balances and lock reservations as deterministic bytes, and `from_bytes(bytes)` restores them, rejecting corrupt or out-of-range data, including overlapping locks. Snapshots written before 0.4.0 load with no locks. In Python, `Clearinghouse` objects also support `pickle` through these.

## Errors

`DerorError` has one variant per invalid input, each with a message naming the bad value. See the `#[error(...)]` attributes at the top of [`lib.rs`](../crates/deror/src/lib.rs) for the full list.
