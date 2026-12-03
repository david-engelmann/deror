# deror examples

Each Python example runs against the bindings built as in the README's [Python build](../README.md#python-build-from-source). Run one with `python examples/<name>.py`.

| Example | What it shows |
| :--- | :--- |
| [quickstart.py](./quickstart.py) | Deferred acceptance with threshold debits, deadlock netting and a jubilee for the README quickstart's three agents |
| [walrasian_and_bundles.py](./walrasian_and_bundles.py) | `match_walrasian` at VCG prices, an all-or-nothing bundle with `match_bundles`, multi-lock netting with `net_multi_deadlocks` and a capped `credit_yield` |
| [advance_locks.py](./advance_locks.py) | Booking a resource ahead of time with an advance lock, a refused overlapping booking and the lock expiring |

The Rust example is [crates/deror/examples/quickstart.rs](../crates/deror/examples/quickstart.rs).

[docs/how-it-works.md](../docs/how-it-works.md) works the quickstart by hand.
