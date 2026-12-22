<div align="center">

![deror, fair lock and slot scheduling for competing AI agents](https://raw.githubusercontent.com/david-engelmann/deror/main/assets/banner.jpg)

# deror

**Schedule shared locks across AI agents using karma credits, stable matching, and deadlock cycle netting**

[![CI](https://github.com/david-engelmann/deror/actions/workflows/ci.yml/badge.svg)](https://github.com/david-engelmann/deror/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/deror?style=flat-square&color=F59E0B)](https://crates.io/crates/deror)
[![docs.rs](https://img.shields.io/docsrs/deror?style=flat-square)](https://docs.rs/deror)
[![PyPI](https://img.shields.io/pypi/v/deror?style=flat-square&color=3776AB)](https://pypi.org/project/deror/)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B%20(abi3)-3776AB?style=flat-square&logo=python&logoColor=white)](https://github.com/david-engelmann/deror/blob/main/crates/deror-py/pyproject.toml)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-10B981?style=flat-square&logo=rust)](https://github.com/david-engelmann/deror/blob/main/crates/deror/src/lib.rs)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?style=flat-square)](https://github.com/david-engelmann/deror/blob/main/LICENSE)

[**The Problem**](#the-problem) · [**Did It Work?**](#did-it-actually-work) · [**Quickstart**](#30-second-quickstart) · [**Docs**](#install--docs)

</div>

---

## The Problem

When 20 coding agents share a repo's test locks and reviewer slots:
- **FIFO queues** keep urgent hotfixes stuck behind low-priority chores (`10.0` epochs p99 wait).
- **Static priority flags** let agents mark everything "urgent" and starve background jobs (`86%` starvation).

`deror` gives each agent a non-transferable Karma balance. Urgent tasks spend Karma to win scarce locks fast (`1.0` epoch wait), quiet agents earn Karma while yielding, and `net_deadlocks` swaps circular lock wait cycles (`A holds X wants Y`, `B holds Y wants X`) atomically in one step.

## Did It Actually Work?

**Verdict: Win on unlocked per-round Walrasian matching vs plain priority queue (`+39.45`, `+++++`, both at `100%` fill), and Loss when 25% advance locks are enabled (`-195.86`, `-----`, fill rate collapses to `59.1%` / `58%` in `Q14`).**

![deror unlocked matching win and advance-lock fill drop](https://raw.githubusercontent.com/david-engelmann/deror/main/assets/money-shot.svg)

In the pre-registered [`scalepan` v0.5 audit](https://github.com/david-engelmann/scalepan/blob/main/docs/results.md) (5 fixed SplitMix64 seeds on Q10/Q14 300-round resource allocation, 16 agents, 10 slots):

| Allocator (300 rounds, 5-seed mean) | Mean Welfare | Capacity Fill Rate | Margin vs Plain PQ (5-Seed Spread) | Verdict |
| :--- | :--- | :--- | :--- | :--- |
| **`deror` (unlocked Walrasian matching)** | **575.93** | **100.0%** | **`+39.45`** (`+38.16` to `+41.38`, `+++++`) | **Win** |
| **Plain Priority Queue** *(strongest baseline: sort max-val)* | 536.48 | **100.0%** | baseline | baseline |
| Stream-Order Greedy (old baseline) | 480.20 | 100.0% | `+95.73` (`deror` minus greedy) | Worse |
| `deror` w/ 25% Advance Locks | 340.62 | **59.1%** | **`-195.86`** (`-202.95` to `-192.76`, `-----`) | **Loss** |

**Assumptions & constraints to know:**
- **Advance locks break capacity utilization (`scalepan` Q14 + v0.5):** Reserving resources exclusively ahead of time leaves unused capacity blocked and drops fill rate from `100%` to `59.1%` (`58%` in Q14, `294`-`334` welfare). Keep allocation unlocked per round.
- **Karma balance cap (Amendment 7):** `deror` validates bids against each agent's Karma balance (test constructed with `initial_karma=1000`); if valuations exceed balances in production, Karma caps expressible bids.
- **Swarm contention (`latest.json`):** Also resolves circular lock deadlocks (`60` netted vs `0`) and lowers p99 urgent wait (`1.0` vs `4.0` static priority) when circular multi-lock waits exist.

## 30-Second Quickstart

```sh
pip install deror   # Python 3.9+ (prebuilt wheels)
cargo add deror   # Rust
```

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

![deror live terminal session](https://raw.githubusercontent.com/david-engelmann/deror/main/assets/demo.svg)

</details>

## Install & Docs

**Rust** (`crates/deror`):

```sh
cargo add deror
```

Or in `Cargo.toml`:

```toml
[dependencies]
deror = "0.4"
```

**Python 3.9+** (`crates/deror-py`):

```sh
pip install deror
```

Prebuilt wheels for Linux (`x86_64`, `aarch64`), macOS (`x86_64`, `aarch64`), and Windows (`x64`) are also attached to [GitHub Releases](https://github.com/david-engelmann/deror/releases/latest). Or build from source:

```sh
python3 -m venv .venv
./.venv/bin/pip install maturin
./.venv/bin/maturin develop --release --manifest-path crates/deror-py/Cargo.toml
```

**Documentation:**
- [How it works](https://github.com/david-engelmann/deror/blob/main/docs/how-it-works.md): How Karma balances, demurrage, deadlock swaps, and advance locks work
- [Math spec](https://github.com/david-engelmann/deror/blob/main/docs/math.md): Stable matching rules, threshold pricing, and deadlock cycle finder
- [API reference](https://github.com/david-engelmann/deror/blob/main/docs/api.md): Clearinghouse, advance locks, and snapshot serialization
- [Benchmark JSON](https://github.com/david-engelmann/deror/blob/main/benchmarks/results/latest.json): 20-agent swarm contention and advance-lock records

## The Agent Economics Suite

| Library | What it does |
| :--- | :--- |
| [`chow`](https://github.com/david-engelmann/chow) | Decide when to trust, verify, or block agent actions using tiered verification thresholds and spot audits |
| [`wald`](https://github.com/david-engelmann/wald) | Early stopping for AI evals and drift monitors using anytime-valid sequential e-processes |
| [`brierbook`](https://github.com/david-engelmann/brierbook) | Aggregate AI judge scores using Brier scoring, correlation discounting, and Bayesian Truth Serum |
| [`kantor`](https://github.com/david-engelmann/kantor) | Pack high-value chunks into an LLM context budget using shadow pricing, dependency closure, and deduplication |
| **`deror`** *(this repo)* | Schedule shared locks across AI agents using karma credits, stable matching, and deadlock cycle netting |
| [`pigou`](https://github.com/david-engelmann/pigou) | Prevent 429 retry storms across AI agent fleets using priority admission and dynamic congestion pricing |
| [`weitzman`](https://github.com/david-engelmann/weitzman) | Order model and tool calls and stop early using Weitzman's Pandora's Box reservation prices |
| [`harsanyi`](https://github.com/david-engelmann/harsanyi) | Attribute credit and prune deadweight steps in multi-agent DAGs using Shapley values |
| [`vickrey`](https://github.com/david-engelmann/vickrey) | Pick the best agent bid and verify delivery using truthful VCG auctions and refundable deposits |
| [`kamenica`](https://github.com/david-engelmann/kamenica) | Compress agent telemetry and audit misleading summaries using rational inattention and Bayesian persuasion |
| [`walras`](https://github.com/david-engelmann/walras) | Allocate shared GPU, token, and review budgets across agent teams using Fisher market equilibrium |
| [`cambist`](https://github.com/david-engelmann/cambist) | Unified v1.0.0 umbrella crate (`cargo add cambist`, `pip install cambist`), 6-stage `ClearingFloor`, and [live WASM playground](https://david-engelmann.github.io/cambist/) |
| [`scalepan`](https://github.com/david-engelmann/scalepan) | Pre-registered benchmark suite and [static empirical report site](https://david-engelmann.github.io/scalepan/) comparing agent-economics libraries against strong simple baselines on shared random streams |

## License

MIT. Copyright (c) 2026 David Engelmann. See [LICENSE](https://github.com/david-engelmann/deror/blob/main/LICENSE).
