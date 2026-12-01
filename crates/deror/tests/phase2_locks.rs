//! Phase 2 oracles for advance lock reservations (0.4.0).
//!
//! The zero double-booking property is tested as a randomized state
//! machine: an independent overlap oracle recomputes the expected
//! outcome of every reservation from the live lock table, and after
//! every operation the table itself is checked for pairwise-disjoint
//! windows per resource and unique ids. Matcher enforcement is pinned
//! on all three matchers: a locked-out bid neither takes the resource
//! nor sets its price.

use std::collections::BTreeMap;

use deror::{BundleRequest, Clearinghouse, DerorError, ResourceRequest, ValuationRequest};

#[derive(Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

fn house(agents: &[&str]) -> Clearinghouse {
    let mut ch = Clearinghouse::new(200.0, 0.0, 1_000.0).unwrap();
    for a in agents {
        ch.register_agent(*a).unwrap();
    }
    ch
}

#[test]
fn window_validation_and_conflict_fields() {
    let mut ch = house(&["ada", "bob"]);
    // Inverted window.
    assert!(matches!(
        ch.reserve_lock("ada", "gpu", 5, 3),
        Err(DerorError::InvalidLockWindow(_))
    ));
    // Unknown agent / blank ids.
    assert!(matches!(
        ch.reserve_lock("mallory", "gpu", 1, 2),
        Err(DerorError::UnknownAgent(_))
    ));
    assert!(matches!(
        ch.reserve_lock("ada", "  ", 1, 2),
        Err(DerorError::EmptyResourceId)
    ));
    let lock = ch.reserve_lock("ada", "gpu", 2, 4).unwrap();
    assert_eq!(lock.agent_id, "ada");
    assert!(lock.covers(2) && lock.covers(4) && !lock.covers(5));

    // Touching the endpoint overlaps (windows are inclusive).
    match ch.reserve_lock("bob", "gpu", 4, 6) {
        Err(DerorError::LockConflict {
            resource,
            holder,
            start_epoch,
            end_epoch,
        }) => {
            assert_eq!(resource, "gpu");
            assert_eq!(holder, "ada");
            assert_eq!((start_epoch, end_epoch), (2, 4));
        }
        other => panic!("expected LockConflict, got {other:?}"),
    }
    // Adjacent-after and adjacent-before windows are fine, as is the
    // same window on a different resource.
    ch.reserve_lock("bob", "gpu", 5, 7).unwrap();
    ch.reserve_lock("bob", "gpu", 0, 1).unwrap();
    ch.reserve_lock("bob", "cpu", 2, 4).unwrap();

    // Retroactive locks are refused once time has moved.
    ch.advance_epoch();
    ch.advance_epoch();
    assert!(matches!(
        ch.reserve_lock("ada", "tpu", 1, 9),
        Err(DerorError::InvalidLockWindow(_))
    ));
    // Cancelling frees the window; unknown ids error.
    let id = lock.id;
    let removed = ch.cancel_lock(id).unwrap();
    assert_eq!(removed.resource_id, "gpu");
    assert!(matches!(
        ch.cancel_lock(id),
        Err(DerorError::UnknownLock(x)) if x == id
    ));
    ch.reserve_lock("bob", "gpu", 3, 4).unwrap();
}

#[test]
fn zero_double_booking_property() {
    let agents = ["a0", "a1", "a2", "a3"];
    let resources = ["gpu", "cpu", "tpu"];
    let mut ch = house(&agents);
    let mut rng = SplitMix64(0x10CC_0001);
    for step in 0..3_000 {
        match rng.below(10) {
            0..=5 => {
                let agent = agents[rng.below(agents.len())];
                let resource = resources[rng.below(resources.len())];
                let start = ch.epoch() + rng.below(4) as u64;
                let end = start + rng.below(4) as u64;
                // Independent oracle: overlap against the live table.
                let expected_conflict = ch.locks().iter().any(|lock| {
                    lock.resource_id == resource
                        && lock.start_epoch <= end
                        && start <= lock.end_epoch
                });
                match ch.reserve_lock(agent, resource, start, end) {
                    Ok(lock) => {
                        assert!(!expected_conflict, "step {step}: booked over an overlap");
                        assert_eq!(lock.agent_id, agent);
                        assert_eq!(lock.resource_id, resource);
                        assert_eq!((lock.start_epoch, lock.end_epoch), (start, end));
                    }
                    Err(DerorError::LockConflict { .. }) => {
                        assert!(expected_conflict, "step {step}: phantom conflict");
                    }
                    Err(other) => panic!("step {step}: unexpected error {other:?}"),
                }
            }
            6..=7 => {
                if !ch.locks().is_empty() {
                    let idx = rng.below(ch.locks().len());
                    let id = ch.locks()[idx].id;
                    ch.cancel_lock(id).unwrap();
                }
            }
            _ => {
                ch.advance_epoch();
            }
        }
        // Invariants after every operation: per-resource windows are
        // pairwise disjoint and ids are unique.
        let locks = ch.locks();
        for (i, a) in locks.iter().enumerate() {
            for b in &locks[i + 1..] {
                assert_ne!(a.id, b.id, "step {step}: duplicate lock id");
                if a.resource_id == b.resource_id {
                    assert!(
                        a.end_epoch < b.start_epoch || b.end_epoch < a.start_epoch,
                        "step {step}: double-booked {} over {:?} vs {:?}",
                        a.resource_id,
                        (a.start_epoch, a.end_epoch),
                        (b.start_epoch, b.end_epoch)
                    );
                }
            }
            assert!(a.start_epoch <= a.end_epoch);
            assert!(
                a.end_epoch >= ch.epoch(),
                "step {step}: expired lock not pruned"
            );
        }
        // Fully independent cross-check: expand every live lock into
        // per-epoch occupancy cells via `covers` (no interval algebra)
        // and require that no (resource, epoch) cell is claimed twice,
        // with `lock_at` agreeing at each lock's first covered epoch.
        let mut cells = std::collections::HashSet::new();
        for lock in locks {
            for epoch in lock.start_epoch..=lock.end_epoch {
                assert!(
                    cells.insert((lock.resource_id.as_str(), epoch)),
                    "step {step}: {} double-booked at epoch {epoch}",
                    lock.resource_id
                );
            }
            assert_eq!(
                ch.lock_at(&lock.resource_id, lock.start_epoch).unwrap().id,
                lock.id
            );
        }
    }
}

#[test]
fn da_matcher_honors_locks() {
    let mut ch = house(&["a_rival", "b_holder"]);
    ch.reserve_lock("b_holder", "gpu", 1, 2).unwrap();
    ch.advance_epoch(); // epoch 1: lock live
    let caps = BTreeMap::from([("gpu".to_string(), 1), ("cpu".to_string(), 1)]);
    let reqs = vec![
        ResourceRequest::new("a_rival", vec!["gpu".into(), "cpu".into()], 80.0).unwrap(),
        ResourceRequest::new("b_holder", vec!["gpu".into()], 50.0).unwrap(),
    ];
    let result = ch.match_resources(&reqs, &caps).unwrap();
    assert_eq!(result.assignments["b_holder"], "gpu");
    assert_eq!(result.assignments["a_rival"], "cpu");
    // The locked-out 80 bid does not set the price: the holder pays the
    // eligible market's price, 0 with no eligible rejection.
    assert_eq!(result.clearing_prices["gpu"], 0.0);
    assert_eq!(result.debits["b_holder"], 0.0);

    // After the window closes the rival's higher bid wins the gpu.
    ch.advance_epoch();
    ch.advance_epoch(); // epoch 3; lock [1,2] pruned
    assert!(ch.locks().is_empty());
    let result = ch.match_resources(&reqs, &caps).unwrap();
    assert_eq!(result.assignments["a_rival"], "gpu");
    assert_eq!(result.clearing_prices["gpu"], 50.0);
}

#[test]
fn walrasian_matcher_honors_locks() {
    let mut ch = house(&["holder", "rival"]);
    ch.reserve_lock("holder", "gpu", 0, 3).unwrap();
    let caps = BTreeMap::from([("gpu".to_string(), 1), ("cpu".to_string(), 1)]);
    let reqs = vec![
        ValuationRequest::new(
            "rival",
            BTreeMap::from([("gpu".to_string(), 90.0), ("cpu".to_string(), 10.0)]),
        )
        .unwrap(),
        ValuationRequest::new(
            "holder",
            BTreeMap::from([("gpu".to_string(), 20.0), ("cpu".to_string(), 5.0)]),
        )
        .unwrap(),
    ];
    let result = ch.match_walrasian(&reqs, &caps).unwrap();
    assert_eq!(result.assignments["holder"], "gpu");
    assert_eq!(result.assignments["rival"], "cpu");
    // Holder's VCG price on the masked matrix: without the holder, the
    // best eligible outcome is rival->cpu (10); with the holder the
    // others get 10 as well, so the externality is 0.
    assert_eq!(result.debits["holder"], 0.0);
}

#[test]
fn bundle_matcher_honors_locks() {
    let mut ch = house(&["holder", "rival"]);
    ch.reserve_lock("holder", "gpu", 0, 3).unwrap();
    let caps = BTreeMap::from([("gpu".to_string(), 1), ("cpu".to_string(), 1)]);
    let reqs = vec![
        BundleRequest::new("rival", vec!["gpu".into(), "cpu".into()], 90.0).unwrap(),
        BundleRequest::new("holder", vec!["gpu".into()], 20.0).unwrap(),
    ];
    let result = ch.match_bundles(&reqs, &caps).unwrap();
    assert_eq!(result.granted_bundles["holder"], vec!["gpu".to_string()]);
    assert!(result.unmatched_agents.contains(&"rival".to_string()));
    assert!(!result.debits.contains_key("rival"));
    // The locked-out rival's density must not set the holder's
    // critical price either: with no eligible competition the holder
    // pays 0 (a no-rival control run pays exactly the same).
    assert_eq!(result.debits["holder"], 0.0);
    let mut control = house(&["holder"]);
    control.reserve_lock("holder", "gpu", 0, 3).unwrap();
    let control_result = control
        .match_bundles(
            &[BundleRequest::new("holder", vec!["gpu".into()], 20.0).unwrap()],
            &caps,
        )
        .unwrap();
    assert_eq!(control_result.debits["holder"], result.debits["holder"]);
}

#[test]
fn expiry_pruning_and_queries() {
    let mut ch = house(&["ada", "bob"]);
    let l1 = ch.reserve_lock("ada", "gpu", 1, 2).unwrap();
    let l2 = ch.reserve_lock("bob", "cpu", 0, 5).unwrap();
    assert_eq!(ch.lock_at("gpu", 1).unwrap().id, l1.id);
    assert_eq!(ch.lock_at("gpu", 2).unwrap().id, l1.id);
    assert!(ch.lock_at("gpu", 3).is_none());
    assert_eq!(ch.active_locks(1).len(), 2);
    assert_eq!(ch.locks_for_agent("bob")[0].id, l2.id);
    ch.advance_epoch();
    ch.advance_epoch();
    ch.advance_epoch(); // epoch 3: gpu lock [1,2] pruned, cpu lock lives
    assert_eq!(ch.locks().len(), 1);
    assert_eq!(ch.locks()[0].id, l2.id);
    // The freed window can be booked again.
    ch.reserve_lock("bob", "gpu", 3, 4).unwrap();
}

#[test]
fn snapshot_roundtrip_legacy_and_id_monotonicity() {
    let mut ch = house(&["ada", "bob"]);
    let l1 = ch.reserve_lock("ada", "gpu", 2, 4).unwrap();
    let _l2 = ch.reserve_lock("bob", "cpu", 1, 1).unwrap();
    let bytes = ch.to_bytes();
    let restored = Clearinghouse::from_bytes(&bytes).unwrap();
    assert_eq!(restored, ch);

    // Cancel the highest live id, snapshot, restore, rebook: the new
    // id must not reuse the cancelled one.
    let mut ch2 = restored.clone();
    ch2.cancel_lock(l1.id).unwrap();
    let bytes2 = ch2.to_bytes();
    let mut restored2 = Clearinghouse::from_bytes(&bytes2).unwrap();
    let l3 = restored2.reserve_lock("ada", "gpu", 2, 4).unwrap();
    assert!(l3.id > l1.id, "id reused: {} vs {}", l3.id, l1.id);

    // Legacy snapshots (no trailing lock section) load with no locks:
    // a lock-free house's bytes minus the 16-byte trailing section
    // (next_lock_id + zero count) are exactly the pre-0.4.0 format.
    let legacy_house = house(&["ada"]);
    let full = legacy_house.to_bytes();
    let legacy = &full[..full.len() - 16];
    let restored_legacy = Clearinghouse::from_bytes(legacy).unwrap();
    assert!(restored_legacy.locks().is_empty());
    assert_eq!(restored_legacy.karma_balance("ada").unwrap(), 200.0);

    // A crafted snapshot with overlapping locks is corrupt, not a
    // double-booking backdoor.
    let mut crafted = full[..full.len() - 16].to_vec();
    crafted.extend_from_slice(&3u64.to_le_bytes()); // next_lock_id
    crafted.extend_from_slice(&2u64.to_le_bytes()); // two locks
    for (id, start, end) in [(1u64, 1u64, 3u64), (2u64, 2u64, 4u64)] {
        crafted.extend_from_slice(&3u64.to_le_bytes());
        crafted.extend_from_slice(b"ada");
        crafted.extend_from_slice(&3u64.to_le_bytes());
        crafted.extend_from_slice(b"gpu");
        crafted.extend_from_slice(&id.to_le_bytes());
        crafted.extend_from_slice(&start.to_le_bytes());
        crafted.extend_from_slice(&end.to_le_bytes());
    }
    assert!(Clearinghouse::from_bytes(&crafted).is_err());
}

#[test]
fn serde_restore_enforces_lock_invariants() {
    // The binary snapshot path validates the lock table; the serde
    // path must too (a downstream user persisting via JSON must not be
    // able to restore a double-booked table).
    let mut ch = house(&["ada", "bob"]);
    ch.reserve_lock("ada", "gpu", 2, 4).unwrap();
    let json = serde_json::to_string(&ch).unwrap();
    let restored: Clearinghouse = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, ch);

    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let locks = value["locks"].as_array().unwrap().clone();
    // Overlapping second lock for bob.
    let mut overlap = locks[0].clone();
    overlap["id"] = serde_json::json!(99);
    overlap["agent_id"] = serde_json::json!("bob");
    overlap["start_epoch"] = serde_json::json!(3);
    value["locks"] = serde_json::Value::Array(vec![locks[0].clone(), overlap]);
    assert!(serde_json::from_value::<Clearinghouse>(value.clone()).is_err());
    // Duplicate lock id.
    let mut dup = locks[0].clone();
    dup["resource_id"] = serde_json::json!("cpu");
    value["locks"] = serde_json::Value::Array(vec![locks[0].clone(), dup]);
    assert!(serde_json::from_value::<Clearinghouse>(value.clone()).is_err());
    // Ghost agent lock.
    let mut ghost = locks[0].clone();
    ghost["id"] = serde_json::json!(7);
    ghost["agent_id"] = serde_json::json!("mallory");
    ghost["resource_id"] = serde_json::json!("cpu");
    value["locks"] = serde_json::Value::Array(vec![ghost]);
    assert!(serde_json::from_value::<Clearinghouse>(value).is_err());
}
