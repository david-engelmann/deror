# Changelog

All notable changes to `deror` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Phase 1 correctness hardening (brief §5, gates G1–G4):
  `crates/deror/tests/phase1_oracles.rs` (8 tests) checks
  Gale–Shapley stability (no blocking pair under the resources'
  bid-then-id priority) of `match_resources` on 1,000 random
  profiles with independently recomputed clearing prices and
  balance updates, karma conservation under burn mode (total
  falls by exactly the debits) and rebate mode (total conserved),
  demurrage compounding and both jubilee modes, the Walrasian
  matcher against brute-force maximum-welfare assignment with
  exact VCG externality payments on 150 random instances,
  deadlock-netting rotation validity, bundle atomicity, and a
  10,000-mutation `from_bytes` fuzz that must never panic. Test
  counts: **11 Rust** (3 unit + 8 integration), **11 Python**.

## [0.2.0] - 2026-11-27

### Added
- Truthful Lehmann–O'Callaghan–Shoham (2002) single-minded atomic bundle matching (`BundleRequest`, `match_bundles`) with $\sqrt{|S|}$ density ranking and exact critical threshold debits.
- Kuhn–Munkres / VCG minimum-price Walrasian unit-demand auction (`ValuationRequest`, `match_walrasian`) over per-resource Karma valuation vectors.
- Multi-lock wait-for deadlock cycle netting (`net_multi_deadlocks`) with Karma-weighted tie-breaking.
- Optional closed-loop Elokda Karma debit rebates (`rebate_debits`), Python GIL release (`py.allow_threads`), and deterministic binary snapshots (`to_bytes` / `from_bytes` + `pickle` support).

## [0.1.0] - 2026-11-27

### Added
- Pure-Rust `deror` crate (`#![forbid(unsafe_code)]`) implementing non-transferable Karma ledgers with yield credits and exponential demurrage (`Clearinghouse`).
- Constrained agent-proposing Gale-Shapley Deferred Acceptance (`match_resources`) with strict `(bid DESC, agent_id ASC)` proposer priority and threshold-clearing Karma debits.
- Multilateral deadlock cycle netter (`net_deadlocks`) combining Tarjan's SCC decomposition, bounded Johnson elementary circuit enumeration, and branch-and-bound maximal vertex-disjoint cycle packing.
- Jubilee reset engine (`proclaim_jubilee`) supporting `"reset_to_baseline"` and `"progressive_haircut"`.
- `PyO3` (`abi3-py39`) Python bindings with complete PEP 484 `.pyi` stubs and `py.typed`.
