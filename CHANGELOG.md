# Changelog

All notable changes to `deror` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

- Suite hygiene: added `deny.toml`, set crate `homepage` to `https://david-engelmann.github.io/scalepan/`, linked `cambist v1.0.0` + live WASM playground and the `scalepan` empirical report site, and decoupled `macos` from blocking GitHub Release creation in `release.yml`.

## [0.4.3] - 2026-12-10

### Changed
- Updated `README.md` (`Did It Actually Work`) and `assets/money-shot.svg` with strong-baseline `scalepan` v0.5 margins, multi-seed spreads, and honest verdicts.
- Removed the redundant `package.homepage` key from `crates/deror/Cargo.toml` to eliminate the Cargo manifest warning.

## [Unreleased]

### Changed
- Launch-readiness packaging & polish: `crates/deror/LICENSE` for clean `.crate` archives, Python package `__version__`, live CI badge in `README.md`, automated GitHub Release artifact upload in `release.yml`, `__repr__` across stateful Python classes.
- Upgraded `deror-py` Python bindings from `pyo3 0.24` to `pyo3 0.30.1` (`abi3-py39`), added `docs/` API reference and index, and refreshed `assets/demo.svg` via `docs/demo/capture.py`.

### Added
- Phase 1 correctness hardening (brief §5, gates G1-G4):
  `crates/deror/tests/phase1_oracles.rs` (8 tests) checks
  Gale-Shapley stability (no blocking pair under the resources'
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

## [0.4.2] - 2026-12-09

### Documentation
- Added one-line `pip install deror` and `cargo add deror` install commands to the top of the `README.md` quickstart, `docs/README.md`, and `docs.rs` crate docs.

## [0.4.1] - 2026-12-08

### Fixed
- Switched relative `README.md` asset and documentation links to canonical GitHub URLs so images and links render on `crates.io` and PyPI.

### Changed
- Added `homepage` metadata to `crates/deror/Cargo.toml` and updated `Cargo.lock` (`serde` / `serde_core` `1.0.230` and `serde_json` (`1.0.157`)).

## [0.4.0] - 2026-11-30

### Added
- Advance lock reservations (`LockReservation`,
  `Clearinghouse::reserve_lock` / `cancel_lock`, queries `locks`,
  `lock_at`, `active_locks`, `locks_for_agent`): exclusive access to
  one resource over an inclusive future epoch window
  `start_epoch..=end_epoch`. Windows must not start in the past;
  overlapping bookings on the same resource are refused with the new
  `LockConflict` error naming the holder and its window, so the lock
  table is pairwise disjoint per resource at all times (zero
  double-booking). While a lock covers the current epoch, all three
  matchers run that resource's market over eligible bidders only: a
  locked-out bid neither takes the resource nor sets its price in
  `match_resources`, in the VCG counterfactuals of `match_walrasian`
  (masked valuation matrix), or in the greedy grants of
  `match_bundles`. Locks cost no Karma, expire as `advance_epoch`
  passes their window, and round-trip through binary snapshots;
  pre-0.4.0 snapshots load with an empty lock table, and crafted
  snapshots carrying overlapping locks or duplicate lock ids are
  rejected as corrupt. Serde restores enforce the same invariants
  through a validating `TryFrom` shadow, so a crafted JSON payload
  cannot restore a double-booked table either. New errors:
  `InvalidLockWindow`, `LockConflict`, `UnknownLock`.
- Oracles (`crates/deror/tests/phase2_locks.rs`, 8 tests): the zero
  double-booking property as a 3,000-step randomized state machine
  (reserve/cancel/advance) checked against an independent overlap
  oracle after every operation; window validation and conflict
  fields; per-matcher enforcement including the price-formation
  exclusion in all three matchers; expiry and pruning; snapshot
  round-trip, legacy compatibility, lock-id monotonicity across
  cancel + restore, and serde-restore invariant enforcement.
  Python bindings expose the full lock API (`LockReservation`).
  Test counts: **19 Rust** (3 unit + 16 integration, plus 1 doc
  test), **15 Python**.
- Benchmark: `bench_swarm_contention.py` gains an advance-lock
  reservation leg (a planner books `lock_0` for epochs 5-7 against
  rivals bidding 80-90 against its 10: 3 of 3 conflicting bookings refused, 0
  double-booked epochs, holder keeps the lock through its window);
  the swarm line reproduces (1.0 ep p99 urgent wait, 60 deadlocks
  netted, 6.12% starvation). Refreshed
  `benchmarks/results/latest.json` (version 0.4.0).

## [0.2.0] - 2026-11-27

### Added
- Truthful Lehmann-O'Callaghan-Shoham (2002) single-minded atomic bundle matching (`BundleRequest`, `match_bundles`) with $\sqrt{|S|}$ density ranking and exact critical threshold debits.
- Kuhn-Munkres / VCG minimum-price Walrasian unit-demand auction (`ValuationRequest`, `match_walrasian`) over per-resource Karma valuation vectors.
- Multi-lock wait-for deadlock cycle netting (`net_multi_deadlocks`) with Karma-weighted tie-breaking.
- Optional closed-loop Elokda Karma debit rebates (`rebate_debits`), Python GIL release (`py.allow_threads`), and deterministic binary snapshots (`to_bytes` / `from_bytes` + `pickle` support).

## [0.1.0] - 2026-11-27

### Added
- Pure-Rust `deror` crate (`#![forbid(unsafe_code)]`) implementing non-transferable Karma ledgers with yield credits and exponential demurrage (`Clearinghouse`).
- Constrained agent-proposing Gale-Shapley Deferred Acceptance (`match_resources`) with strict `(bid DESC, agent_id ASC)` proposer priority and threshold-clearing Karma debits.
- Multilateral deadlock cycle netter (`net_deadlocks`) combining Tarjan's SCC decomposition, bounded Johnson elementary circuit enumeration, and branch-and-bound maximal vertex-disjoint cycle packing.
- Jubilee reset engine (`proclaim_jubilee`) supporting `"reset_to_baseline"` and `"progressive_haircut"`.
- `PyO3` (`abi3-py39`) Python bindings with complete PEP 484 `.pyi` stubs and `py.typed`.
