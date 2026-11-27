use std::collections::BTreeMap;

use deror::{Clearinghouse, JubileeMode, ResourceRequest};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut ch = Clearinghouse::new(100.0, 0.05, 500.0)?;
    for id in ["urg_01", "bg_01", "bg_02"] {
        ch.register_agent(id)?;
    }

    let reqs = vec![
        ResourceRequest::new("urg_01", vec!["rev_0".into(), "lock_0".into()], 65.0)?,
        ResourceRequest::new("bg_01", vec!["rev_0".into(), "lock_0".into()], 25.0)?,
        ResourceRequest::new("bg_02", vec!["lock_0".into()], 18.0)?,
    ];
    let caps = BTreeMap::from([("rev_0".into(), 1), ("lock_0".into(), 1)]);
    let matched = ch.match_resources(&reqs, &caps)?;
    println!(
        "Assignments={:?} | ClearingPrices={:?} | Unmatched={:?}",
        matched.assignments, matched.clearing_prices, matched.unmatched_agents
    );

    let holdings = BTreeMap::from([
        ("urg_01".into(), "lock_0".into()),
        ("bg_01".into(), "lock_1".into()),
        ("bg_02".into(), "lock_2".into()),
    ]);
    let wants = BTreeMap::from([
        ("urg_01".into(), "lock_1".into()),
        ("bg_01".into(), "lock_2".into()),
        ("bg_02".into(), "lock_0".into()),
    ]);
    let plan = ch.net_deadlocks(&holdings, &wants)?;
    println!(
        "Netted {} agents across {} cycle(s): {:?}",
        plan.agents_resolved,
        plan.cycles.len(),
        plan.cycles
    );

    ch.advance_epoch();
    let jub = ch.proclaim_jubilee(JubileeMode::ProgressiveHaircut, Some(80.0), 0.5)?;
    println!("Jubilee erased {:.2} Karma", jub.karma_erased);
    Ok(())
}
