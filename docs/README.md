# deror docs

This folder documents the `deror` crate and its Python bindings. Every page names the method in [`crates/deror/src/lib.rs`](../crates/deror/src/lib.rs) that does the work, so you can read the code behind each statement.

## Install

```sh
pip install deror   # Python 3.9+ (prebuilt wheels)
cargo add deror   # Rust
```

| Page | What it covers |
| :--- | :--- |
| [api.md](./api.md) | Each public type and method, its inputs, its result fields and the errors it returns |
| [how-it-works.md](./how-it-works.md) | The quickstart worked by hand, covering deferred acceptance, threshold debits, deadlock netting, demurrage and a jubilee, with a block that prints each result |
| [../examples/README.md](../examples/README.md) | An index of the examples |
| [../README.md](../README.md) | Plain-English overview, benchmark chart, quickstart, and suite links |
| [../crates/deror/examples/quickstart.rs](../crates/deror/examples/quickstart.rs) | The Rust example shown in the README |
| [../examples/quickstart.py](../examples/quickstart.py) | The same flow through the Python bindings |
| [../examples/walrasian_and_bundles.py](../examples/walrasian_and_bundles.py) | `match_walrasian` with VCG prices, `match_bundles`, `net_multi_deadlocks` and a capped `credit_yield` |
| [../examples/advance_locks.py](../examples/advance_locks.py) | An advance lock booking, a refused overlapping booking, and matching while the lock is in force and after it expires |
| [../examples/rebate_and_snapshot.py](../examples/rebate_and_snapshot.py) | Debits with and without the rebate, the `max_karma` cap, and a snapshot round trip, explained in [../examples/README.md](../examples/README.md#rebates-and-snapshots) |
| [../crates/deror/tests/phase2_locks.rs](../crates/deror/tests/phase2_locks.rs) | Tests for lock windows, the no-double-booking property against an independent overlap check, and each matcher honoring locks |
| [../benchmarks/bench_swarm_contention.py](../benchmarks/bench_swarm_contention.py) | The benchmark script, with recorded results in [../benchmarks/results/latest.json](../benchmarks/results/latest.json) |
| [demo/capture.py](./demo/capture.py) | Renders a real command's output to an SVG, used for [../assets/demo.svg](../assets/demo.svg) |
| [../CHANGELOG.md](../CHANGELOG.md) | Changes by release |
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | Local checks to run before a pull request |
| [math.md](./math.md) | Formal equations, decision rules, and theoretical guarantees |

Running `cargo doc --no-deps -p deror --open` builds the API reference locally from the `///` comments in the source.

## The five parts

1. **Karma ledger.** Each registered agent starts with the same Karma balance. There is no call that moves Karma between agents. Balances go down when an agent wins a resource, go up through capped yield credits, and shrink by the demurrage rate every epoch. See [api.md](./api.md#clearinghouse-and-ledger).
2. **Matching.** Agents bid Karma, never more than they hold. `match_resources` runs deferred acceptance on ranked preferences, `match_walrasian` finds the assignment with the highest total valuation and charges VCG prices, and `match_bundles` grants all-or-nothing bundles. Each winner is debited a price set by competing bids, not by its own bid. See [api.md](./api.md#matching).
3. **Deadlock netting.** When agents hold resources while waiting for resources other agents hold, `net_deadlocks` and `net_multi_deadlocks` find cycles in the wait-for graph and return vertex-disjoint swap plans that resolve as many agents as possible. See [api.md](./api.md#deadlock-netting).
4. **Jubilee.** `proclaim_jubilee` either resets every balance to the starting value or cuts the part of each balance above a cap, so Karma does not pile up with a few agents over time. See [api.md](./api.md#jubilee).
5. **Advance locks.** `reserve_lock` books one resource for one agent over a window of epochs. Overlapping bookings on the same resource are refused, and while a lock is in force the matchers give that resource to its holder only. See [api.md](./api.md#advance-locks).
