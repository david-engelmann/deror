<div align="center">

![deror, fair lock and slot scheduling for competing AI agents](./assets/banner.jpg)

# deror

**Let competing AI agents share locks, files, and reviewer slots using internal karma credits so urgent tasks finish 10x faster without starving background work.**

[![CI](https://github.com/david-engelmann/deror/actions/workflows/ci.yml/badge.svg)](https://github.com/david-engelmann/deror/actions/workflows/ci.yml)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B%20(abi3)-3776AB?style=flat-square&logo=python&logoColor=white)](./crates/deror-py/pyproject.toml)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-10B981?style=flat-square&logo=rust)](./crates/deror/src/lib.rs)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?style=flat-square)](./LICENSE)

[**The Problem**](#the-problem) · [**Did It Work?**](#did-it-actually-work) · [**Quickstart**](#30-second-quickstart) · [**Docs**](#install--docs)

</div>

---

## The Problem

When 20 coding agents share a repo's test locks and reviewer slots:
- **FIFO queues** keep urgent hotfixes stuck behind low-priority chores (`10.0` epochs p99 wait).
- **Static priority flags** let agents mark everything "urgent" and starve background jobs (`86%` starvation).

`deror` gives each agent a non-transferable Karma balance. Urgent tasks spend Karma to win scarce locks fast (`1.0` epoch wait), quiet agents earn Karma while yielding, and `net_deadlocks` swaps circular lock wait cycles (`A holds X wants Y`, `B holds Y wants X`) atomically in one step.

## Did It Actually Work?

**Yes for open lock matching and deadlock clearing (1.0 vs 10.0 ep wait, 60 deadlocks netted); avoid over-reserving advance locks.**

![deror urgent wait and starvation comparison](./assets/money-shot.svg)

| Allocator (20 agents, 200 epochs) | p99 Urgent Wait | Deadlocks Cleared | Background Starvation |
| :--- | :--- | :--- | :--- |
| **`deror` (Karma + Matching)** | **1.0 ep** | **60** | **6.1%** |
| FIFO Queue | 10.0 ep | 0 | 0.5% |
| Static Priority Flag | 4.0 ep | 0 | **86.0%** |

**When it helps vs. when it does not:**
- **Confirmed in `scalepan` Q10:** Unlocked per-round Karma matching beats greedy ranking on welfare (`576.6` vs `478.4` at 100% fill rate, surviving strategic bid games).
- **Important warning (`scalepan` Q14):** Letting 25% of agents reserve multi-epoch advance locks cut resource fill rate from `100%` to `58%` and dropped mean welfare from `576.6` to `294-334`, because locking a resource blocks idle capacity. Keep advance locks rare.

## 30-Second Quickstart

**Rust:**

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

**Python:**

```python
from deror import Clearinghouse, ResourceRequest

ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0)
for agent in ["urg_01", "bg_01", "bg_02"]:
    ch.register_agent(agent)

matched = ch.match_resources(
    requests=[ResourceRequest("urg_01", ["rev_0", "lock_0"], bid=65.0), ResourceRequest("bg_01", ["rev_0", "lock_0"], bid=25.0)],
    capacities={"rev_0": 1, "lock_0": 1},
)
print(matched.assignments, matched.clearing_prices)
```

<details>
<summary>Terminal session recording</summary>

![deror live terminal session](./assets/demo.svg)

</details>

## Install & Docs

**Rust** (`crates/deror`):

```toml
[dependencies]
deror = { git = "https://github.com/david-engelmann/deror" }
```

**Python 3.9+** (`crates/deror-py`):

```sh
python3 -m venv .venv
./.venv/bin/pip install maturin
./.venv/bin/maturin develop --release --manifest-path crates/deror-py/Cargo.toml
```

**Documentation:**
- [How it works](./docs/how-it-works.md): How Karma balances, demurrage, deadlock swaps, and advance locks work
- [Math spec](./docs/math.md): Stable matching rules, threshold pricing, and deadlock cycle finder
- [API reference](./docs/api.md): Clearinghouse, advance locks, and snapshot serialization
- [Benchmark JSON](./benchmarks/results/latest.json): 20-agent swarm contention and advance-lock records

## The Agent Economics Suite

| Library | What it does |
| :--- | :--- |
| [`chow`](https://github.com/david-engelmann/chow) | Route each agent action to the cheapest check that pays for itself |
| [`wald`](https://github.com/david-engelmann/wald) | Stop eval runs early without inflating false alarms |
| [`brierbook`](https://github.com/david-engelmann/brierbook) | Combine multiple AI judges while down-weighting correlated clones |
| [`kantor`](https://github.com/david-engelmann/kantor) | Pack the highest-value context into a token budget while cutting duplicates and broken deps |
| **`deror`** *(this repo)* | Share scarce locks across agents without starvation or circular deadlocks |
| [`pigou`](https://github.com/david-engelmann/pigou) | Prioritize high-value agent requests during traffic spikes to stop 429 retry storms |
| [`weitzman`](https://github.com/david-engelmann/weitzman) | Order expensive model/tool calls and stop once you have a good-enough answer |
| [`harsanyi`](https://github.com/david-engelmann/harsanyi) | Measure which workflow steps actually earn their cost and prune deadweight |
| [`vickrey`](https://github.com/david-engelmann/vickrey) | Pick subagent contractors using second-score auctions and anti-shirking escrows |
| [`kamenica`](https://github.com/david-engelmann/kamenica) | Compress noisy telemetry into compact signals and audit framing bias |
| [`walras`](https://github.com/david-engelmann/walras) | Balance shared GPU, context, and reviewer budgets across competing agent teams |
| [`scalepan`](https://github.com/david-engelmann/scalepan) | Pre-registered benchmark suite showing where each library beats simple baselines and where it does not |

## License

MIT. Copyright (c) 2026 David Engelmann. See [LICENSE](./LICENSE).
