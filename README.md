# deror

Deterministic non-monetary Karma clearinghouse, constrained Gale-Shapley matcher, multilateral cycle deadlock netter, and Jubilee reset engine in pure Rust (`deror`) with Python bindings (`PyO3` + `maturin`).

## Mathematical Model

`deror` allocates unpriced scarce internal swarm resources (locks, merge queues, reviewer slots, compute) without transferable currency:

1. **Non-Transferable Karma Ledger & Demurrage:**
   Each registered agent $a$ holds non-transferable Karma $k_a \in [0, k_{\max}]$ (no inter-agent transfer API exists). Cooperative yielding credits $k_a \leftarrow \min(k_{\max}, k_a + \Delta)$, while `advance_epoch()` applies exponential demurrage:
   $$k_a \leftarrow k_a(1 - \delta), \qquad \delta \in [0, 1)$$

2. **Constrained Gale-Shapley Deferred Acceptance & Threshold Debits (`match_resources`):**
   Agents submit `ResourceRequest { agent_id, preferences, bid }` subject to $0 \le \text{bid} \le k_a$, while each resource $r$ has slot capacity $c_r \in \mathbb{N}$ and strict proposer ranking $(\text{bid DESC},\; \text{agent\_id ASC})$. Under agent-proposing Deferred Acceptance, let $b_r^{\text{rej}}$ be the highest bid among agents rejected by $r$ ($0.0$ if none were rejected). Every agent matched to $r$ is debited by the threshold-clearing price $b_r^{\text{rej}} \le \text{bid}_a \le k_a$.

3. **Multilateral Cycle Netting (`net_deadlocks`):**
   From `holdings` and `wants`, `deror` constructs the wait-for digraph ($a \to b \iff a \ne b$ and $\text{wants}[a] = \text{holdings}[b]$), isolates non-trivial strongly connected components via Tarjan's algorithm, enumerates elementary circuits via bounded Johnson search, and packs vertex-disjoint swap cycles `[(agent, release_resource, acquire_resource)]` maximizing resolved agents.

4. **Jubilee Reset (`proclaim_jubilee`):**
   - `"reset_to_baseline"`: $k_a \leftarrow k_{\text{init}}$
   - `"progressive_haircut"`: $k_a \leftarrow \min(k_a, \text{cap}) + \max(0, k_a - \text{cap})(1 - h)$

## Usage

### Rust

```rust
use std::collections::BTreeMap;
use deror::{Clearinghouse, JubileeMode, ResourceRequest};

let mut ch = Clearinghouse::new(100.0, 0.05, 500.0)?;
ch.register_agent("urg_01")?;
ch.register_agent("bg_01")?;

let reqs = vec![
    ResourceRequest::new("urg_01", vec!["lock_0".into()], 60.0)?,
    ResourceRequest::new("bg_01", vec!["lock_0".into(), "lock_1".into()], 20.0)?,
];
let caps = BTreeMap::from([("lock_0".into(), 1), ("lock_1".into(), 1)]);
let matched = ch.match_resources(&reqs, &caps)?;

let holdings = BTreeMap::from([("urg_01".into(), "lock_0".into()), ("bg_01".into(), "lock_1".into())]);
let wants = BTreeMap::from([("urg_01".into(), "lock_1".into()), ("bg_01".into(), "lock_0".into())]);
let plan = ch.net_deadlocks(&holdings, &wants)?;

ch.advance_epoch();
let jubilee = ch.proclaim_jubilee(JubileeMode::ProgressiveHaircut, Some(150.0), 0.5)?;
```

### Python

```python
from deror import Clearinghouse, ResourceRequest

ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0)
ch.register_agent("urg_01")
ch.register_agent("bg_01")

res = ch.match_resources(
    [
        ResourceRequest("urg_01", ["lock_0"], 60.0),
        ResourceRequest("bg_01", ["lock_0", "lock_1"], 20.0),
    ],
    {"lock_0": 1, "lock_1": 1},
)
plan = ch.net_deadlocks(
    holdings={"urg_01": "lock_0", "bg_01": "lock_1"},
    wants={"urg_01": "lock_1", "bg_01": "lock_0"},
)
```

## Benchmark (`benchmarks/bench_swarm_contention.py`)

Measured across 200 epochs with 20 agents (10 long-running background jobs, 6 persistent priority-flagging agents, and 4 bursty urgent responders) contending for 4 exclusive locks and 2 reviewer slots:

```text
deror 20-Agent Swarm Contention Benchmark (200 epochs, 4 locks + 2 reviewer slots)
Runtime: 127.14 ms
------------------------------------------------------------------------------
Allocator                  p99 Urgent Wait   Deadlocks Netted  Starvation Rate
------------------------------------------------------------------------------
deror (Karma + GS)                  1.0 ep                 60            6.12%
FIFO Queue                         10.0 ep                  0            0.49%
Static Priority Flag                4.0 ep                  0           86.00%
------------------------------------------------------------------------------
```

## License

MIT License — Copyright (c) 2026 David Engelmann.
