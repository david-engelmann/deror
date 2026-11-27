# Changelog

All notable changes to `deror` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-27

### Added
- Pure-Rust `deror` crate (`#![forbid(unsafe_code)]`) implementing non-transferable Karma ledgers with yield credits and exponential demurrage (`Clearinghouse`).
- Constrained agent-proposing Gale-Shapley Deferred Acceptance (`match_resources`) with strict `(bid DESC, agent_id ASC)` proposer priority and threshold-clearing Karma debits.
- Multilateral deadlock cycle netter (`net_deadlocks`) combining Tarjan's SCC decomposition, bounded Johnson elementary circuit enumeration, and branch-and-bound maximal vertex-disjoint cycle packing.
- Jubilee reset engine (`proclaim_jubilee`) supporting `"reset_to_baseline"` and `"progressive_haircut"`.
- `PyO3` (`abi3-py39`) Python bindings with complete PEP 484 `.pyi` stubs and `py.typed`.
