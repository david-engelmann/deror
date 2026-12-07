# deror: Mathematical Specification

> Looking for the plain-English overview? See [../README.md](../README.md) or [how-it-works.md](./how-it-works.md).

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
