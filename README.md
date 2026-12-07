<div align="center">

![deror, karma clearinghouse and deadlock cycle netting](./assets/banner.jpg)

# deror

**Non-monetary Karma clearinghouse, constrained Gale-Shapley matching, multilateral deadlock netting, and Jubilee resets for multi-agent swarms.**

[![CI](https://github.com/david-engelmann/deror/actions/workflows/ci.yml/badge.svg)](https://github.com/david-engelmann/deror/actions/workflows/ci.yml)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B%20(abi3)-3776AB?style=flat-square&logo=python&logoColor=white)](./crates/deror-py/pyproject.toml)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-10B981?style=flat-square&logo=rust)](./crates/deror/src/lib.rs)
[![License: MIT](https://img.shields.io/badge/license-MIT-F43F5E?style=flat-square)](./LICENSE)

[**Quickstart**](#quickstart) · [**Money Shot & Benchmarks**](#benchmark-20-agent-swarm-contention-over-200-epochs) · [**Mathematical Spec**](#mathematical-specification) · [**API Reference**](#api-reference) · [**Agent Economics Suite**](#the-agent-economics-suite)

</div>

---

`deror` gives each agent a Karma balance that cannot be transferred and shrinks a little every epoch, assigns contended resources by agent-proposing deferred acceptance on Karma bids and debits each winner the highest bid its resource turned away, turns wait-for cycles among blocked agents into swap plans that release them, and periodically resets or haircuts large balances.

## Run It

From a fresh clone, with a stable Rust toolchain:

```sh
git clone https://github.com/david-engelmann/deror
cd deror
cargo run -q -p deror --example quickstart
```

Output:

```text
Assignments={"bg_01": "lock_0", "urg_01": "rev_0"} | ClearingPrices={"lock_0": 18.0, "rev_0": 25.0} | Unmatched=["bg_02"]
Netted 3 agents across 1 cycle(s): [[SwapStep { agent_id: "bg_01", release_resource: "lock_1", acquire_resource: "lock_2" }, SwapStep { agent_id: "bg_02", release_resource: "lock_2", acquire_resource: "lock_0" }, SwapStep { agent_id: "urg_01", release_resource: "lock_0", acquire_resource: "lock_1" }]]
Jubilee erased 7.50 Karma
```

The example is [`crates/deror/examples/quickstart.rs`](./crates/deror/examples/quickstart.rs). It registers three agents with 100 Karma each, matches them to one reviewer slot and one lock by deferred acceptance, nets a three-agent deadlock cycle, advances one epoch of demurrage and applies a progressive haircut above 80 Karma. The same flow through the Python bindings is [`examples/quickstart.py`](./examples/quickstart.py).

## Scope

| In scope | Entry point |
| :--- | :--- |
| Karma ledger with no transfer between agents, per-epoch demurrage and capped yield credits | `Clearinghouse::new`, `register_agent`, `credit_yield`, `advance_epoch` |
| Optional rebate of collected debits to the registered agents that won nothing | `Clearinghouse::with_rebate` (Python `rebate_debits=True`) |
| Single-unit matching on ranked preferences and one Karma bid, each winner debited the highest bid its resource rejected | `match_resources` |
| Unit-demand matching on per-resource valuations, maximum-welfare assignment with VCG debits | `match_walrasian` |
| All-or-nothing bundle requests ranked by bid over the square root of bundle size, each winner debited its critical bid | `match_bundles` |
| Wait-for cycle netting for agents holding one resource or several | `net_deadlocks`, `net_multi_deadlocks` |
| Jubilee reset to the starting balance, or a haircut on the part of each balance above a cap | `proclaim_jubilee` |
| Booking a resource for one agent over a window of epochs, with overlapping bookings refused | `reserve_lock`, `cancel_lock`, `lock_at` |
| Ledger snapshots as bytes | `to_bytes`, `from_bytes` (Python pickling) |
| Python bindings for the same API | `crates/deror-py` |

| Out of scope | Notes |
| :--- | :--- |
| Acquiring or releasing real locks, or carrying out a swap plan | The crate returns assignments, debits and swap steps, and the caller applies them |
| Moving Karma from one agent to another | There is no transfer call, by design (see [CONTRIBUTING.md](./CONTRIBUTING.md)) |
| Exhaustive cycle search on very large wait-for graphs | Cycle enumeration stops at 2,000 cycles per strongly connected component and cycle packing at 15,000 search steps, and the best plan found so far is returned |
| Money, networking and persistence | The crate is a pure library with `serde` and `thiserror` as its only dependencies |

## Related Repos

- [`vickrey`](https://github.com/david-engelmann/vickrey) picks contractors through score auctions and VCG procurement and sizes audit escrows.
- [`harsanyi`](https://github.com/david-engelmann/harsanyi) assigns credit to agents in a pipeline and prunes the ones that cost more than they add.
- [`chow`](https://github.com/david-engelmann/chow) routes work through inspection tiers and spot audits.
- [`pigou`](https://github.com/david-engelmann/pigou) prices congestion and admission for shared resources.

## Docs

- [docs/README.md](./docs/README.md) is the docs index.
- [docs/api.md](./docs/api.md) covers each public type and method, its inputs and its result fields.
- [docs/how-it-works.md](./docs/how-it-works.md) works the quickstart match, debits, netting and karma changes by hand.
- [examples/README.md](./examples/README.md) lists the examples and what each one shows.
- [CHANGELOG.md](./CHANGELOG.md) lists changes by release.
- [CONTRIBUTING.md](./CONTRIBUTING.md) lists the local checks.
- [SECURITY.md](./SECURITY.md) covers reporting a vulnerability.

---

## Why `deror` Exists

Multi-agent swarms constantly contend over unpriced internal bottlenecks such as repository write locks, merge queues, sandbox GPUs, and human reviewer slots:
- **Plain FIFO queues** bury genuine urgent incidents behind slow multi-epoch background jobs (`10.0`-epoch p99 wait).
- **Boolean `urgent=True` flags** trigger an instant tragedy of the commons: noisy agents mark every task urgent, **starving `86.0%` of background jobs** while degrading urgent latency.
- **Real-money internal markets** invite inter-agent bribery, ledger exploits, and runaway wealth concentration.
- **Multi-lock upgrades** (`A` holds `lock_0` wanting `lock_1`, `B` holds `lock_1` wanting `lock_0`) freeze slots until coarse timeouts expire.

Named after *deror* (דְּרוֹר, the classical *Jubilee* release from runaway debt/wealth concentration), `deror` clears internal swarm contention without transferable money via **demurrage-bearing Karma**, **threshold-clearing Gale-Shapley Deferred Acceptance**, **Tarjan + Johnson multilateral cycle netting**, and **periodic Jubilee haircuts**.

![deror 20-agent swarm contention money shot](./assets/money-shot.svg)

---

## Live Terminal Session

![deror benchmark terminal capture](./assets/demo.svg)

This image is the benchmark's real output. [`docs/demo/capture.py`](./docs/demo/capture.py) runs the command and draws what it prints, so the image can be refreshed after a change. With the virtual environment from the Python install below active, run

```sh
python docs/demo/capture.py --out assets/demo.svg --title "deror swarm contention benchmark" --shown-command "python benchmarks/bench_swarm_contention.py" -- python benchmarks/bench_swarm_contention.py
```

---

## Installation

The `deror` crate and Python package are not published to crates.io or PyPI yet, so install from the GitHub repository.

### Rust (from git)

```bash
cargo add deror --git https://github.com/david-engelmann/deror
```

### Python (build from source)

The bindings build with [maturin](https://www.maturin.rs/) inside a virtual environment.

```bash
git clone https://github.com/david-engelmann/deror
cd deror
python -m venv .venv
source .venv/bin/activate
pip install maturin
maturin develop --release --manifest-path crates/deror-py/Cargo.toml
```

---

## Quickstart

### Python

```python
from deror import Clearinghouse, ResourceRequest

ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0)
for agent_id in ["urg_01", "bg_01", "bg_02"]:
    ch.register_agent(agent_id)

# 1. Constrained Gale-Shapley Deferred Acceptance + threshold-clearing Karma debits
matched = ch.match_resources(
    requests=[
        ResourceRequest("urg_01", ["rev_0", "lock_0"], bid=65.0),
        ResourceRequest("bg_01", ["rev_0", "lock_0"], bid=25.0),
        ResourceRequest("bg_02", ["lock_0"], bid=18.0),
    ],
    capacities={"rev_0": 1, "lock_0": 1},
)
print(matched.assignments, matched.clearing_prices, matched.debits)

# 2. Atomic Tarjan SCC + Johnson multilateral deadlock cycle netting
plan = ch.net_deadlocks(
    holdings={"urg_01": "lock_0", "bg_01": "lock_1", "bg_02": "lock_2"},
    wants={"urg_01": "lock_1", "bg_01": "lock_2", "bg_02": "lock_0"},
)
print(plan.cycles)  # [[('bg_01', 'lock_1', 'lock_2'), ('bg_02', 'lock_2', 'lock_0'), ('urg_01', 'lock_0', 'lock_1')]]

# 3. Epoch demurrage & periodic Jubilee reset
ch.advance_epoch()
report = ch.proclaim_jubilee(mode="progressive_haircut", cap=150.0, haircut_rate=0.5)
```

Output:

```text
{'bg_01': 'lock_0', 'urg_01': 'rev_0'} {'lock_0': 18.0, 'rev_0': 25.0} {'bg_01': 18.0, 'urg_01': 25.0}
[[('bg_01', 'lock_1', 'lock_2'), ('bg_02', 'lock_2', 'lock_0'), ('urg_01', 'lock_0', 'lock_1')]]
```

### Rust

```rust
use std::collections::BTreeMap;
use deror::{Clearinghouse, JubileeMode, ResourceRequest};

fn main() -> Result<(), deror::DerorError> {
    let mut ch = Clearinghouse::new(100.0, 0.05, 500.0)?;
    ch.register_agent("urg_01")?;
    ch.register_agent("bg_01")?;

    let reqs = vec![
        ResourceRequest::new("urg_01", vec!["lock_0".into()], 60.0)?,
        ResourceRequest::new("bg_01", vec!["lock_0".into(), "lock_1".into()], 20.0)?,
    ];
    let caps = BTreeMap::from([("lock_0".into(), 1), ("lock_1".into(), 1)]);
    let matched = ch.match_resources(&reqs, &caps)?;
    assert_eq!(matched.clearing_prices["lock_0"], 20.0);

    let _ = ch.proclaim_jubilee(JubileeMode::ResetToBaseline, None, 0.5)?;
    Ok(())
}
```

### More Matchers

[`examples/walrasian_and_bundles.py`](./examples/walrasian_and_bundles.py) clears two GPUs with `match_walrasian` at VCG prices, grants an all-or-nothing lock bundle with `match_bundles`, nets a deadlock where one agent holds two locks with `net_multi_deadlocks`, and caps a yield credit with `credit_yield`. With the virtual environment from the Python install above active, run

```sh
python examples/walrasian_and_bundles.py
```

Output:

```text
walrasian: {'a': 'gpu_1', 'b': 'gpu_0'} prices {'gpu_0': 33.0, 'gpu_1': 25.0} unmatched ['c']
bundles: {'a': ['lock_0', 'lock_1'], 'c': ['lock_2']} debits {'a': 28.28, 'c': 0.0} unmatched ['b']
multi-lock netting: 1 cycle, 3 agents resolved, [[('a', 'lock_3', 'lock_1'), ('b', 'lock_1', 'lock_2'), ('c', 'lock_2', 'lock_3')]]
{'a': 46.72, 'b': 67.0, 'c': 100.0}
c after an 80.0 yield credit (cap 150.0): 150.00
```

---

## Architecture & Clearinghouse Cycle

```mermaid
flowchart LR
    REQ["Agent ResourceRequests<br/>0 ≤ bid ≤ k_a"] --> GS["Constrained Gale-Shapley DA<br/>Priority: (bid DESC, id ASC)"]
    GS --> DEB["Threshold-Clearing Debit<br/>Pay max rejected bid b_r^rej"]
    DEB --> DL["Wait-For Digraph<br/>Tarjan SCC + Johnson Circuits"]
    DL --> SWAP["Maximal Vertex-Disjoint<br/>Atomic Swap Cycles"]
    SWAP --> EPOCH["Demurrage k_a(1 - δ)<br/>+ Jubilee Haircuts"]
    EPOCH --> REQ
```

---

## Mathematical Specification

1. **Non-Transferable Karma Ledger & Demurrage:**
   Registered agents hold Karma $k_a \in [0, k_{\max}]$ with zero inter-agent transfer API. Cooperative yielding credits $k_a \leftarrow \min(k_{\max}, k_a + \Delta)$; `advance_epoch()` applies exponential demurrage $k_a \leftarrow k_a(1 - \delta)$.
2. **Constrained Gale-Shapley & Threshold Debits (`match_resources`):**
   Each resource $r$ has capacity $c_r \in \mathbb{N}$ and strict proposer ranking $(\text{bid DESC},\; \text{agent\_id ASC})$. Under agent-proposing Deferred Acceptance, let $b_r^{\text{rej}}$ be the highest bid among agents rejected by $r$ ($0.0$ if uncontended). Every agent matched to $r$ is debited by $b_r^{\text{rej}} \le \text{bid}_a \le k_a$, guaranteeing non-negative balances and zero blocking pairs.
3. **Multilateral Cycle Netting (`net_deadlocks`):**
   Directed wait-for edges $a \to b$ ($a \ne b$, $\text{wants}[a] = \text{holdings}[b]$) are decomposed into non-trivial SCCs via Tarjan's $O(V + E)$ algorithm, elementary circuits are enumerated via bounded Johnson search, and vertex-disjoint swap cycles `[(agent, release_resource, acquire_resource)]` are packed via branch-and-bound to maximize resolved agents.
4. **Jubilee Reset (`proclaim_jubilee`):**
   - `"reset_to_baseline"`: $k_a \leftarrow k_{\text{init}}$
   - `"progressive_haircut"`: $k_a \leftarrow \min(k_a, \text{cap}) + \max(0, k_a - \text{cap})(1 - h)$

---

## API Reference

| Type / Method | Signature | Description |
| :--- | :--- | :--- |
| `ResourceRequest` | `(agent_id, preferences, bid)` | Ranked resource request bounded by agent's current Karma. |
| `Clearinghouse` | `(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0, rebate_debits=False)` | Non-monetary Karma ledger (with optional closed-loop Elokda rebates & `pickle` snapshots). |
| `register_agent` / `karma_balance` / `credit_yield` | `(agent_id[, amount])` | Agent registration, balance query, and capped cooperative yield credit. |
| `match_resources` / `match_walrasian` | `(requests, capacities) -> MatchResult` | Constrained Gale-Shapley DA (`ResourceRequest`) and truthful Kuhn-Munkres/VCG Walrasian auction (`ValuationRequest`). |
| `match_bundles` | `(requests, capacities) -> BundleMatchResult` | Truthful Lehmann $\sqrt{\|S\|}$ all-or-nothing complementary lock allocation (`BundleRequest`). |
| `net_deadlocks` / `net_multi_deadlocks` | `(holdings, wants) -> NettingPlan` | Single- and multi-lock Tarjan SCC + Johnson vertex-disjoint atomic swap `cycles`. |
| `advance_epoch` / `proclaim_jubilee` | `(mode="reset_to_baseline", cap=None, haircut_rate=0.5) -> JubileeReport` | Exponential demurrage step and Jubilee inequality reset. |
| `LockReservation` | `(id, agent_id, resource_id, start_epoch, end_epoch)` | An advance lock: exclusive access to one resource over an inclusive epoch window (0.4.0). |
| `reserve_lock` / `cancel_lock` | `(agent_id, resource_id, start_epoch, end_epoch) -> LockReservation` | Book or cancel an advance lock. Overlapping bookings on a resource are refused (`LockConflict`): zero double-booking. |
| `locks` / `lock_at` / `active_locks` / `locks_for_agent` | queries | Inspect the lock table. Expired locks are pruned by `advance_epoch`. |

---

## Advance Lock Reservations (0.4.0)

Any registered agent can book a resource ahead of time with `reserve_lock(agent_id, resource_id, start_epoch, end_epoch)`. The window is inclusive, must not start in the past, and must not overlap any existing lock on the same resource: an overlapping booking is refused with a `LockConflict` naming the current holder and its window, so the lock table is pairwise disjoint per resource at all times (zero double-booking, fuzz-verified as a randomized state machine against an independent overlap oracle). While a lock covers the current epoch, all three matchers run that resource's market over eligible bidders only: a locked-out bid neither takes the resource nor sets its price, in `match_resources`, in the VCG counterfactuals of `match_walrasian` (computed on the masked valuation matrix), and in the greedy grants of `match_bundles`. Locks cost no Karma, expire as `advance_epoch` passes their window, and persist through binary snapshots (pre-0.4.0 snapshots load with an empty lock table).

The benchmark's reservation leg books `lock_0` for epochs 5 to 7 against rivals bidding 80 and 90 against its 10: all three conflicting bookings are refused, the planner holds the lock for all 3 epochs of its window, an adjacent booking holds the following 2, and no epoch double-books.

[`examples/advance_locks.py`](./examples/advance_locks.py) books `lock_0` for one agent over epochs 1 and 2, shows a rival's overlapping booking refused, and runs `match_resources` across four epochs. With the virtual environment from the Python install above active, run

```sh
python examples/advance_locks.py
```

Output:

```text
booked lock 1: planner holds lock_0 for epochs 1 to 2
rival booking refused: lock conflict on resource 'lock_0': already locked by 'planner' for epochs 1..=2
epoch 0: lock holder none    winner {'rival': 'lock_0'} price {'lock_0': 10.0}
epoch 1: lock holder planner winner {'planner': 'lock_0'} price {'lock_0': 0.0}
epoch 2: lock holder planner winner {'planner': 'lock_0'} price {'lock_0': 0.0}
epoch 3: lock holder none    winner {'rival': 'lock_0'} price {'lock_0': 10.0}
locks left: 0
```

---

## Benchmark: 20-Agent Swarm Contention Over 200 Epochs

Reproduce locally with `./.venv/bin/python benchmarks/bench_swarm_contention.py`:

```text
deror 20-Agent Swarm Contention Benchmark (200 epochs, 4 locks + 2 reviewer slots)
------------------------------------------------------------------------------
Allocator                  p99 Urgent Wait   Deadlocks Netted  Starvation Rate
------------------------------------------------------------------------------
deror (Karma + GS)                  1.0 ep                 60            6.12%
FIFO Queue                         10.0 ep                  0            0.49%
Static Priority Flag                4.0 ep                  0           86.00%
------------------------------------------------------------------------------

Advance-lock reservation leg (0.4.0)
Conflicting bookings refused: 3 of 3; double-booked epochs: 0 of 10
Planner held lock_0 through its window: 3 of 3 epochs (bid 10 vs 90/80); adjacent holder: 2 of 2 epochs
```

<!-- bench-provenance:start -->
> **Library time:** median **62.55 ms** (IQR 27.47 to 111.08 ms) over 5 runs · median wall 1201.93 ms · AMD EPYC 9D25 (shared VM) · rustc 1.91.1 · Python 3.12.3 · measured at parent 731cd4f · [raw results](./benchmarks/results/latest.json)
<!-- bench-provenance:end -->

---

## The Agent Economics Suite

Each library implements one mechanism for one decision an autonomous agent system makes repeatedly.

| Library | Mechanism |
| :--- | :--- |
| [`chow`](https://github.com/david-engelmann/chow) | Costly state verification, Bellman cascades, and spot-audit scheduling |
| [`wald`](https://github.com/david-engelmann/wald) | Anytime-valid betting e-processes, confidence sequences, and drift detectors |
| [`brierbook`](https://github.com/david-engelmann/brierbook) | Correlation-discounted judge markets, calibration reports, and Bayesian Truth Serum |
| [`kantor`](https://github.com/david-engelmann/kantor) | Shadow-priced, dependency-closed context compilation and submodular overlap discounting |
| **`deror`** *(this repo)* | Non-monetary karma clearinghouse, matching, advance locks, and deadlock netting |
| [`pigou`](https://github.com/david-engelmann/pigou) | Multi-resource congestion tolls, per-tenant budget caps, and queue admission pricing |
| [`weitzman`](https://github.com/david-engelmann/weitzman) | Pandora's Box reservation prices, conjugate prior updates, and sequential search |
| [`harsanyi`](https://github.com/david-engelmann/harsanyi) | Counterfactual DAG Shapley credit attribution, Owen sampling, and step pruning |
| [`vickrey`](https://github.com/david-engelmann/vickrey) | Second-score procurement auctions, optimal reserve scores, VCG, and escrows |
| [`kamenica`](https://github.com/david-engelmann/kamenica) | Rational-inattention channel frontier compression and persuasion auditing |
| [`walras`](https://github.com/david-engelmann/walras) | Fisher, CES, and Arrow-Debreu general equilibrium clearing with KKT certificates |
| [`scalepan`](https://github.com/david-engelmann/scalepan) | Pre-registered benchmarks comparing each mechanism against strong baselines |

---
## License

MIT License. Copyright (c) 2026 David Engelmann. See [LICENSE](./LICENSE).
