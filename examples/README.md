# deror examples

Each Python example runs against the bindings built as in the README's [Python build](../README.md#python-build-from-source). Run one with `python examples/<name>.py`.

| Example | What it shows |
| :--- | :--- |
| [quickstart.py](./quickstart.py) | Deferred acceptance with threshold debits, deadlock netting and a jubilee for the README quickstart's three agents |
| [walrasian_and_bundles.py](./walrasian_and_bundles.py) | `match_walrasian` at VCG prices, an all-or-nothing bundle with `match_bundles`, multi-lock netting with `net_multi_deadlocks` and a capped `credit_yield` |
| [advance_locks.py](./advance_locks.py) | Booking a resource ahead of time with an advance lock, a refused overlapping booking and the lock expiring |
| [rebate_and_snapshot.py](./rebate_and_snapshot.py) | Where the clearing debits go with and without `rebate_debits`, the `max_karma` cap on a rebate, and a `to_bytes` and `pickle` round trip |

The Rust example is [crates/deror/examples/quickstart.rs](../crates/deror/examples/quickstart.rs).

[docs/how-it-works.md](../docs/how-it-works.md) works the quickstart by hand.

## Rebates and snapshots

```sh
python examples/rebate_and_snapshot.py
```

Output:

```text
no rebate
  assignments {'bg_01': 'lock_0', 'urg_01': 'rev_0'}  debits {'bg_01': 18.0, 'urg_01': 25.0}
  balances {'urg_01': 75.0, 'bg_01': 82.0, 'bg_02': 100.0, 'idle_01': 100.0}  total 357.0
rebate
  assignments {'bg_01': 'lock_0', 'urg_01': 'rev_0'}  debits {'bg_01': 18.0, 'urg_01': 25.0}
  balances {'urg_01': 75.0, 'bg_01': 82.0, 'bg_02': 121.5, 'idle_01': 121.5}  total 400.0
rebate, max_karma 110
  assignments {'bg_01': 'lock_0', 'urg_01': 'rev_0'}  debits {'bg_01': 18.0, 'urg_01': 25.0}
  balances {'urg_01': 75.0, 'bg_01': 82.0, 'bg_02': 110.0, 'idle_01': 110.0}  total 377.0
snapshot: 199 bytes, lock 1 on lock_0 for epochs 2 to 4
  from_bytes balances match True, rebate_debits True, max_karma 500.0, lock at epoch 3 held by bg_02
  pickle     balances match True, rebate_debits True, max_karma 500.0, lock at epoch 3 held by bg_02
```

The match is the quickstart's. `urg_01` wins `rev_0` and pays 25, and `bg_01` wins `lock_0` and pays 18, for 43 Karma in debits. Without a rebate those 43 leave the ledger and the total falls from 400 to 357. With a rebate they are split equally between the two registered agents that won nothing, so `bg_02` and `idle_01` each get 21.5 and the total stays at 400. `idle_01` never bid and still gets a share. With `max_karma` at 110, each share is cut at the cap, so 2 x 11.5 = 23 Karma is lost and the total is 377. The snapshot keeps the balances, the settings and the advance lock, both through `from_bytes` and through `pickle`.
