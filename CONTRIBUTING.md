# Contributing to `deror`

Contributions are welcome! `deror` maintains strict non-transferability (no inter-agent transfer surface), zero blocking pairs in Gale-Shapley matching, vertex-disjoint atomic cycle swaps, and `#![forbid(unsafe_code)]`.

## Local Verification Gates

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./.venv/bin/maturin develop --manifest-path crates/deror-py/Cargo.toml
./.venv/bin/pytest tests/
./.venv/bin/python benchmarks/bench_swarm_contention.py
```

## Engineering Rules

1. Never add a direct Karma transfer API between agents (preserving collusion/bribery immunity).
2. `match_resources` must validate every request atomically prior to debiting balances, and guarantee zero blocking pairs.
3. Keep `crates/deror` free of `pyo3`, network, and async dependencies.
