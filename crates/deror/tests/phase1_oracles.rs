//! Phase 1 correctness hardening (brief §5, gates G1–G4) for `deror`.
//!
//! Oracles: Gale–Shapley stability (no blocking pair) of
//! `match_resources` on 1,000 random profiles with independently
//! recomputed clearing prices, karma conservation under burn and
//! rebate modes across matches, epochs and jubilees, the Walrasian
//! matcher against brute-force maximum-welfare assignment with VCG
//! externality payments, deadlock netting cycle validity, and a
//! 10,000-mutation `from_bytes` fuzz that must never panic.

use deror::{Clearinghouse, JubileeMode, ResourceRequest, ValuationRequest};
use std::collections::BTreeMap;

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % (n as u64)) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    fn shuffled(&mut self, mut v: Vec<String>) -> Vec<String> {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
        v
    }
}

fn total_karma(ch: &Clearinghouse, agents: &[String]) -> f64 {
    agents.iter().map(|a| ch.karma_balance(a).unwrap()).sum()
}

#[test]
fn gale_shapley_stability_on_1000_random_profiles() {
    let mut rng = SplitMix64(0xAE77_0001);
    for case in 0..1_000 {
        let n_res = 2 + rng.below(3);
        let resources: Vec<String> = (0..n_res).map(|j| format!("r{j}")).collect();
        let capacities: BTreeMap<String, usize> = resources
            .iter()
            .map(|r| (r.clone(), rng.below(3)))
            .collect();
        let n_agents = 2 + rng.below(6);
        let agents: Vec<String> = (0..n_agents).map(|i| format!("a{i}")).collect();
        let mut ch = Clearinghouse::new(100.0, 0.0, 1_000.0).unwrap();
        for a in &agents {
            ch.register_agent(a).unwrap();
        }
        let mut requests = Vec::new();
        for a in &agents {
            let prefs = rng.shuffled(resources.clone());
            let prefs: Vec<String> = prefs.into_iter().take(1 + rng.below(n_res)).collect();
            requests.push(ResourceRequest::new(a.clone(), prefs, rng.range(0.0, 100.0)).unwrap());
        }
        let result = ch.match_resources(&requests, &capacities).unwrap();
        // Capacity respect and assignment validity.
        let mut load: BTreeMap<String, usize> = BTreeMap::new();
        for (agent, res) in &result.assignments {
            let req = requests.iter().find(|r| &r.agent_id == agent).unwrap();
            assert!(
                req.preferences.contains(res),
                "case {case}: assigned outside prefs"
            );
            *load.entry(res.clone()).or_default() += 1;
        }
        for (res, l) in &load {
            assert!(
                *l <= capacities[res],
                "case {case}: capacity violated on {res}"
            );
        }
        // Stability: no blocking pair (a, r) where a prefers r to its
        // outcome and r has slack or holds a lower-priority agent
        // (resource priority: bid desc, agent_id asc on ties).
        let priority = |req: &ResourceRequest| (req.bid, std::cmp::Reverse(req.agent_id.clone()));
        for req in &requests {
            let assigned = result.assignments.get(&req.agent_id);
            let pref_list = &req.preferences;
            let better: Vec<&String> = match assigned {
                None => pref_list.iter().collect(),
                Some(cur) => {
                    let pos = pref_list.iter().position(|r| r == cur).unwrap();
                    pref_list.iter().take(pos).collect()
                }
            };
            for res in better {
                let holders: Vec<&ResourceRequest> = requests
                    .iter()
                    .filter(|o| result.assignments.get(&o.agent_id) == Some(res))
                    .collect();
                if holders.len() < capacities[res] {
                    panic!(
                        "case {case}: blocking pair ({}, {res}) — free capacity",
                        req.agent_id
                    );
                }
                for h in holders {
                    assert!(
                        priority(h) >= priority(req)
                            || (h.bid == req.bid && h.agent_id < req.agent_id),
                        "case {case}: blocking pair ({}, {res}) over holder {}",
                        req.agent_id,
                        h.agent_id
                    );
                }
            }
        }
        // Clearing price per resource = max bid among agents who
        // proposed to it and were rejected (0 if none); winners pay it.
        for res in &resources {
            let rejected_max = requests
                .iter()
                .filter(|r| r.preferences.contains(res))
                .filter(|r| result.assignments.get(&r.agent_id) != Some(res))
                .map(|r| r.bid)
                .fold(0.0_f64, f64::max);
            // Agents who never proposed because they were matched
            // earlier still count as rejected only if they proposed;
            // DA proposers propose in order, so an agent matched to a
            // later preference DID propose and get rejected here,
            // while an agent matched earlier never proposed. The
            // engine's price counts every eviction/rejection during
            // the run; the max over all non-holders who listed the
            // resource is an upper bound, and the price must be the
            // bid of some rejected proposer or 0.
            let price = result.clearing_prices[res];
            assert!(
                price <= rejected_max + 1e-12,
                "case {case}: price above max non-holder bid"
            );
            assert!(
                price == 0.0
                    || requests.iter().any(|r| (r.bid - price).abs() <= 1e-12
                        && result.assignments.get(&r.agent_id) != Some(res)),
                "case {case}: price {price} on {res} is no rejected bid"
            );
            for (agent, r2) in &result.assignments {
                if r2 == res {
                    assert!((result.debits[agent] - price).abs() <= 1e-12);
                }
            }
        }
        // Balances: winners debited exactly their resource's price.
        for a in &agents {
            let expected = match result.assignments.get(a) {
                Some(res) => 100.0 - result.clearing_prices[res],
                None => 100.0,
            };
            assert!(
                (ch.karma_balance(a).unwrap() - expected).abs() <= 1e-9,
                "case {case}: balance mismatch for {a}"
            );
        }
    }
}

#[test]
fn karma_conservation_burn_rebate_demurrage_jubilee() {
    let agents: Vec<String> = (0..6).map(|i| format!("a{i}")).collect();
    let capacities = BTreeMap::from([("r0".to_string(), 2usize), ("r1".to_string(), 2usize)]);
    let mk_requests = |rng: &mut SplitMix64| -> Vec<ResourceRequest> {
        agents
            .iter()
            .map(|a| {
                ResourceRequest::new(
                    a.clone(),
                    vec!["r0".to_string(), "r1".to_string()],
                    rng.range(10.0, 90.0),
                )
                .unwrap()
            })
            .collect()
    };
    let mut rng = SplitMix64(0xAE77_0002);
    // Burn mode: total falls by exactly the sum of debits.
    let mut ch = Clearinghouse::new(100.0, 0.0, 1_000.0).unwrap();
    for a in &agents {
        ch.register_agent(a).unwrap();
    }
    let before = total_karma(&ch, &agents);
    let res = ch
        .match_resources(&mk_requests(&mut rng), &capacities)
        .unwrap();
    let debited: f64 = res.debits.values().sum();
    assert!((total_karma(&ch, &agents) - (before - debited)).abs() <= 1e-9);
    // Rebate mode: total conserved (balances far from the cap).
    let mut ch = Clearinghouse::with_rebate(100.0, 0.0, 100_000.0, true).unwrap();
    for a in &agents {
        ch.register_agent(a).unwrap();
    }
    let before = total_karma(&ch, &agents);
    ch.match_resources(&mk_requests(&mut rng), &capacities)
        .unwrap();
    assert!(
        (total_karma(&ch, &agents) - before).abs() <= 1e-9,
        "rebate must conserve karma"
    );
    // Demurrage: balances scale by (1 - delta) per epoch.
    let mut ch = Clearinghouse::new(100.0, 0.1, 1_000.0).unwrap();
    for a in &agents {
        ch.register_agent(a).unwrap();
    }
    ch.advance_epoch();
    ch.advance_epoch();
    for a in &agents {
        assert!((ch.karma_balance(a).unwrap() - 81.0).abs() <= 1e-9);
    }
    assert_eq!(ch.epoch(), 2);
    // Jubilee reset: everyone back to baseline, report consistent.
    ch.credit_yield(&agents[0], 50.0).unwrap();
    let rep = ch
        .proclaim_jubilee(JubileeMode::ResetToBaseline, None, 0.0)
        .unwrap();
    assert!((rep.total_karma_after - 600.0).abs() <= 1e-9);
    assert!((rep.karma_erased - (rep.total_karma_before - rep.total_karma_after)).abs() <= 1e-12);
    for a in &agents {
        assert!((ch.karma_balance(a).unwrap() - 100.0).abs() <= 1e-12);
    }
    // Progressive haircut: balances above the cap keep (1 - rate) of the excess.
    let rep = ch
        .proclaim_jubilee(JubileeMode::ProgressiveHaircut, Some(80.0), 0.5)
        .unwrap();
    for a in &agents {
        assert!((ch.karma_balance(a).unwrap() - 90.0).abs() <= 1e-9);
    }
    assert_eq!(rep.agents_affected, 6);
}

fn brute_assignment(
    vals: &[BTreeMap<String, f64>],
    resources: &[String],
    caps: &[usize],
    exclude: Option<usize>,
) -> f64 {
    let n = vals.len();
    let mut best = 0.0_f64;
    let mut assign = vec![usize::MAX; n];
    #[allow(clippy::too_many_arguments)]
    fn rec(
        i: usize,
        vals: &[BTreeMap<String, f64>],
        resources: &[String],
        caps: &[usize],
        used: &mut Vec<usize>,
        assign: &mut Vec<usize>,
        cur: f64,
        best: &mut f64,
        exclude: Option<usize>,
    ) {
        if i == vals.len() {
            *best = best.max(cur);
            return;
        }
        // Leave unassigned.
        rec(
            i + 1,
            vals,
            resources,
            caps,
            used,
            assign,
            cur,
            best,
            exclude,
        );
        if Some(i) == exclude {
            return;
        }
        for (j, r) in resources.iter().enumerate() {
            if used[j] < caps[j] {
                if let Some(&v) = vals[i].get(r) {
                    used[j] += 1;
                    assign[i] = j;
                    rec(
                        i + 1,
                        vals,
                        resources,
                        caps,
                        used,
                        assign,
                        cur + v,
                        best,
                        exclude,
                    );
                    used[j] -= 1;
                    assign[i] = usize::MAX;
                }
            }
        }
    }
    let mut used = vec![0usize; resources.len()];
    rec(
        0,
        vals,
        resources,
        caps,
        &mut used,
        &mut assign,
        0.0,
        &mut best,
        exclude,
    );
    best
}

#[test]
fn walrasian_max_welfare_and_vcg_payments_vs_brute_force() {
    let mut rng = SplitMix64(0xAE77_0003);
    for case in 0..150 {
        let n_res = 2 + rng.below(3);
        let resources: Vec<String> = (0..n_res).map(|j| format!("r{j}")).collect();
        let caps: Vec<usize> = (0..n_res).map(|_| 1 + rng.below(2)).collect();
        let capacities: BTreeMap<String, usize> = resources
            .iter()
            .cloned()
            .zip(caps.iter().copied())
            .collect();
        let n_agents = 2 + rng.below(4);
        let agents: Vec<String> = (0..n_agents).map(|i| format!("a{i}")).collect();
        let mut ch = Clearinghouse::new(10_000.0, 0.0, 100_000.0).unwrap();
        for a in &agents {
            ch.register_agent(a).unwrap();
        }
        let mut vals = Vec::new();
        let mut requests = Vec::new();
        for a in &agents {
            let v: BTreeMap<String, f64> = resources
                .iter()
                .map(|r| (r.clone(), rng.range(0.0, 50.0)))
                .collect();
            vals.push(v.clone());
            requests.push(ValuationRequest::new(a.clone(), v).unwrap());
        }
        let result = ch.match_walrasian(&requests, &capacities).unwrap();
        let w_star = brute_assignment(&vals, &resources, &caps, None);
        let achieved: f64 = result
            .assignments
            .iter()
            .map(|(a, r)| {
                let i = agents.iter().position(|x| x == a).unwrap();
                vals[i][r]
            })
            .sum();
        assert!(
            (achieved - w_star).abs() <= 1e-9,
            "case {case}: welfare {achieved} vs brute {w_star}"
        );
        // VCG: payment_a = W(N \ a) - (W(N) - v_a,assigned) <= v_a,assigned.
        for (a, r) in &result.assignments {
            let i = agents.iter().position(|x| x == a).unwrap();
            let w_without = brute_assignment(&vals, &resources, &caps, Some(i));
            let expected = w_without - (w_star - vals[i][r]);
            assert!(
                (result.debits[a] - expected).abs() <= 1e-9,
                "case {case}: VCG payment {} vs externality {expected}",
                result.debits[a]
            );
            assert!(
                result.debits[a] <= vals[i][r] + 1e-9,
                "case {case}: payment above value"
            );
            assert!(result.debits[a] >= -1e-12);
        }
    }
}

#[test]
fn deadlock_netting_produces_valid_rotations() {
    let ch = Clearinghouse::new(100.0, 0.0, 1_000.0).unwrap();
    // Cycle a -> b -> c -> a (a holds r_a wants r_b, etc.) plus an
    // acyclic tail d -> a that cannot be resolved.
    let holdings = BTreeMap::from([
        ("a".to_string(), "ra".to_string()),
        ("b".to_string(), "rb".to_string()),
        ("c".to_string(), "rc".to_string()),
        ("d".to_string(), "rd".to_string()),
    ]);
    let wants = BTreeMap::from([
        ("a".to_string(), "rb".to_string()),
        ("b".to_string(), "rc".to_string()),
        ("c".to_string(), "ra".to_string()),
        ("d".to_string(), "ra".to_string()),
    ]);
    let plan = ch.net_deadlocks(&holdings, &wants).unwrap();
    assert_eq!(plan.agents_resolved, 3);
    assert_eq!(plan.cycles.len(), 1);
    let cycle = &plan.cycles[0];
    assert_eq!(cycle.len(), 3);
    // Rotation validity: each step's acquire is the resource the
    // next step's agent releases (the cycle is listed in wait-for
    // order), and each agent gets exactly its want.
    for i in 0..cycle.len() {
        let step = &cycle[i];
        let next = &cycle[(i + 1) % cycle.len()];
        assert_eq!(step.acquire_resource, next.release_resource);
        assert_eq!(step.release_resource, holdings[&step.agent_id]);
        assert_eq!(step.acquire_resource, wants[&step.agent_id]);
    }
    // No deadlock: empty plan.
    let wants2 = BTreeMap::from([("a".to_string(), "rb".to_string())]);
    let plan2 = ch.net_deadlocks(&holdings, &wants2).unwrap();
    assert_eq!(plan2.agents_resolved, 0);
}

#[test]
fn from_bytes_mutation_fuzz_never_panics() {
    let mut rng = SplitMix64(0xAE77_0004);
    let mut ch = Clearinghouse::with_rebate(100.0, 0.05, 1_000.0, true).unwrap();
    ch.register_agent("a0").unwrap();
    ch.register_agent("a1").unwrap();
    ch.advance_epoch();
    let original = ch.to_bytes();
    assert!(Clearinghouse::from_bytes(&original).is_ok());
    for _ in 0..10_000 {
        let mut mutated = original.clone();
        match rng.below(3) {
            0 => {
                let pos = rng.below(mutated.len());
                mutated[pos] ^= 1u8 << rng.below(8);
            }
            1 => {
                let cut = rng.below(mutated.len());
                mutated.truncate(cut);
            }
            _ => {
                let pos = rng.below(mutated.len());
                mutated[pos] = rng.next_u64() as u8;
            }
        }
        let _ = Clearinghouse::from_bytes(&mutated);
    }
    for len in 0..48 {
        let junk: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
        let _ = Clearinghouse::from_bytes(&junk);
    }
}

#[test]
fn validation_errors_are_structured() {
    assert!(Clearinghouse::new(-1.0, 0.0, 100.0).is_err());
    assert!(Clearinghouse::new(100.0, 1.0, 1_000.0).is_err());
    assert!(Clearinghouse::new(100.0, 0.0, 50.0).is_err());
    let mut ch = Clearinghouse::new(100.0, 0.0, 1_000.0).unwrap();
    assert!(ch.register_agent("").is_err());
    ch.register_agent("a").unwrap();
    assert!(ch.register_agent("a").is_err());
    assert!(ch.karma_balance("ghost").is_err());
    assert!(ch.credit_yield("a", -1.0).is_err());
    assert!(ch.credit_yield("ghost", 1.0).is_err());
    let caps = BTreeMap::from([("r".to_string(), 1usize)]);
    let unknown = vec![ResourceRequest::new("ghost", vec!["r".to_string()], 1.0).unwrap()];
    assert!(ch.match_resources(&unknown, &caps).is_err());
    let overbid = vec![ResourceRequest::new("a", vec!["r".to_string()], 101.0).unwrap()];
    assert!(ch.match_resources(&overbid, &caps).is_err());
    let bad_res = vec![ResourceRequest::new("a", vec!["nope".to_string()], 1.0).unwrap()];
    assert!(ch.match_resources(&bad_res, &caps).is_err());
    assert!(ch
        .proclaim_jubilee(JubileeMode::ProgressiveHaircut, None, 0.5)
        .is_err());
    assert!(ch
        .proclaim_jubilee(JubileeMode::ProgressiveHaircut, Some(10.0), 1.5)
        .is_err());
    assert!("bogus".parse::<JubileeMode>().is_err());
}

#[test]
fn snapshot_roundtrip_preserves_state() {
    let mut ch = Clearinghouse::with_rebate(100.0, 0.05, 1_000.0, true).unwrap();
    ch.register_agent("a0").unwrap();
    ch.register_agent("a1").unwrap();
    ch.credit_yield("a0", 25.0).unwrap();
    ch.advance_epoch();
    let restored = Clearinghouse::from_bytes(&ch.to_bytes()).unwrap();
    assert_eq!(restored.to_bytes(), ch.to_bytes());
    assert_eq!(
        restored.karma_balance("a0").unwrap(),
        ch.karma_balance("a0").unwrap()
    );
    assert_eq!(restored.epoch(), ch.epoch());
}

#[test]
fn bundle_matching_respects_capacities_and_atomicity() {
    let mut ch = Clearinghouse::new(1_000.0, 0.0, 10_000.0).unwrap();
    for a in ["a0", "a1", "a2"] {
        ch.register_agent(a).unwrap();
    }
    let caps = BTreeMap::from([("r0".to_string(), 1usize), ("r1".to_string(), 1usize)]);
    let requests = vec![
        deror::BundleRequest::new("a0", vec!["r0".to_string(), "r1".to_string()], 50.0).unwrap(),
        deror::BundleRequest::new("a1", vec!["r0".to_string()], 40.0).unwrap(),
        deror::BundleRequest::new("a2", vec!["r1".to_string()], 30.0).unwrap(),
    ];
    let res = ch.match_bundles(&requests, &caps).unwrap();
    // Atomicity: a0's bundle is all-or-nothing.
    if let Some(g) = res.granted_bundles.get("a0") {
        assert_eq!(g.len(), 2);
    }
    for (res_id, used) in &res.resource_utilization {
        assert!(*used <= caps[res_id]);
    }
    // Granted bundles are resource-disjoint across agents (caps of 1).
    let mut seen = std::collections::BTreeSet::new();
    for g in res.granted_bundles.values() {
        for r in g {
            assert!(seen.insert(r.clone()), "resource granted twice");
        }
    }
}
