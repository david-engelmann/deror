# Security Policy

## Scope & Guarantees

`deror` is a pure-Rust resource-matching and deadlock-resolution library:
- `#![forbid(unsafe_code)]` enforced in `crates/deror`.
- Non-transferable Karma ledger prevents inter-agent bribery and balance-drain exploits.
- Bounded Johnson circuit enumeration (`MAX_CYCLES_PER_SCC`) and bounded branch-and-bound packing prevent algorithmic complexity DoS on dense wait-for graphs.

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `0.1.x` | Yes |

## Reporting a Vulnerability

Please report security or soundness issues privately via GitHub Security Advisories on [`david-engelmann/deror`](https://github.com/david-engelmann/deror/security/advisories).
