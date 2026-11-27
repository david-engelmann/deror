#![forbid(unsafe_code)]
//! Non-monetary Karma clearinghouse, constrained Gale-Shapley matcher, multilateral cycle
//! deadlock netter, and Jubilee reset engine.
//!
//! `deror` allocates contended internal swarm resources (locks, merge queues, reviewer slots,
//! compute) without transferable currency using non-transferable Karma subject to exponential
//! demurrage, threshold-clearing Deferred Acceptance, Tarjan + Johnson cycle netting, and
//! periodic Jubilee resets.
//!
//! # Quickstart
//!
//! ```rust
//! use std::collections::BTreeMap;
//! use deror::{Clearinghouse, JubileeMode, ResourceRequest};
//!
//! let mut ch = Clearinghouse::new(100.0, 0.05, 500.0).unwrap();
//! ch.register_agent("urg_01").unwrap();
//! ch.register_agent("bg_01").unwrap();
//!
//! let reqs = vec![
//!     ResourceRequest::new("urg_01", vec!["lock_0".into()], 60.0).unwrap(),
//!     ResourceRequest::new("bg_01", vec!["lock_0".into(), "lock_1".into()], 20.0).unwrap(),
//! ];
//! let caps = BTreeMap::from([("lock_0".into(), 1), ("lock_1".into(), 1)]);
//! let matched = ch.match_resources(&reqs, &caps).unwrap();
//! assert_eq!(matched.assignments["urg_01"], "lock_0");
//! assert_eq!(matched.clearing_prices["lock_0"], 20.0);
//!
//! let holdings = BTreeMap::from([("urg_01".into(), "lock_0".into()), ("bg_01".into(), "lock_1".into())]);
//! let wants = BTreeMap::from([("urg_01".into(), "lock_1".into()), ("bg_01".into(), "lock_0".into())]);
//! let plan = ch.net_deadlocks(&holdings, &wants).unwrap();
//! assert_eq!(plan.agents_resolved, 2);
//!
//! ch.advance_epoch();
//! let _ = ch.proclaim_jubilee(JubileeMode::ResetToBaseline, None, 0.5).unwrap();
//! ```

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_CYCLES_PER_SCC: usize = 2_000;
const MAX_BNB_VISITS: usize = 15_000;

/// Errors returned by `deror` clearinghouse operations.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum DerorError {
    #[error("invalid initial_karma: {0} (must be finite and >= 0)")]
    InvalidInitialKarma(f64),
    #[error("invalid demurrage_rate: {0} (must be finite and in [0, 1))")]
    InvalidDemurrageRate(f64),
    #[error("invalid max_karma: {max} for initial_karma {initial} (must satisfy max > 0 and initial <= max)")]
    InvalidMaxKarma { max: f64, initial: f64 },
    #[error("agent_id must be non-empty")]
    EmptyAgentId,
    #[error("resource_id must be non-empty")]
    EmptyResourceId,
    #[error("duplicate agent registration: '{0}'")]
    DuplicateAgent(String),
    #[error("unknown agent: '{0}'")]
    UnknownAgent(String),
    #[error("duplicate request submitted by agent '{0}'")]
    DuplicateAgentRequest(String),
    #[error("unknown resource '{resource}' requested by agent '{agent}'")]
    UnknownResource { agent: String, resource: String },
    #[error("duplicate resource '{resource}' in preferences of agent '{agent}'")]
    DuplicatePreference { agent: String, resource: String },
    #[error("invalid yield credit amount: {0} (must be finite and >= 0)")]
    InvalidYieldAmount(f64),
    #[error("invalid bid {bid} for agent '{agent}' with balance {balance} (must satisfy 0 <= bid <= balance)")]
    InvalidBid {
        agent: String,
        bid: f64,
        balance: f64,
    },
    #[error("invalid jubilee mode: '{0}' (expected 'reset_to_baseline' or 'progressive_haircut')")]
    InvalidJubileeMode(String),
    #[error("invalid jubilee parameters: {0}")]
    InvalidJubileeParams(&'static str),
}

/// Jubilee reset policy mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JubileeMode {
    ResetToBaseline,
    ProgressiveHaircut,
}

impl JubileeMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ResetToBaseline => "reset_to_baseline",
            Self::ProgressiveHaircut => "progressive_haircut",
        }
    }
}

impl FromStr for JubileeMode {
    type Err = DerorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "reset_to_baseline" => Ok(Self::ResetToBaseline),
            "progressive_haircut" => Ok(Self::ProgressiveHaircut),
            other => Err(DerorError::InvalidJubileeMode(other.to_owned())),
        }
    }
}

/// Agent resource request submitted to [`Clearinghouse::match_resources`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceRequest {
    pub agent_id: String,
    pub preferences: Vec<String>,
    pub bid: f64,
}

impl ResourceRequest {
    pub fn new(
        agent_id: impl Into<String>,
        preferences: Vec<String>,
        bid: f64,
    ) -> Result<Self, DerorError> {
        let agent_id = agent_id.into();
        if agent_id.trim().is_empty() {
            return Err(DerorError::EmptyAgentId);
        }
        if !bid.is_finite() || bid < 0.0 {
            return Err(DerorError::InvalidBid {
                agent: agent_id,
                bid,
                balance: f64::NAN,
            });
        }
        let mut seen = HashSet::with_capacity(preferences.len());
        for pref in &preferences {
            if pref.trim().is_empty() {
                return Err(DerorError::EmptyResourceId);
            }
            if !seen.insert(pref.as_str()) {
                return Err(DerorError::DuplicatePreference {
                    agent: agent_id,
                    resource: pref.clone(),
                });
            }
        }
        Ok(Self {
            agent_id,
            preferences,
            bid,
        })
    }
}

/// Result of constrained Deferred Acceptance + threshold-clearing debit [`Clearinghouse::match_resources`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchResult {
    pub assignments: BTreeMap<String, String>,
    pub unmatched_agents: Vec<String>,
    pub clearing_prices: BTreeMap<String, f64>,
    pub debits: BTreeMap<String, f64>,
}

/// One step `(agent, release_resource, acquire_resource)` in an atomic deadlock swap cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwapStep {
    pub agent_id: String,
    pub release_resource: String,
    pub acquire_resource: String,
}

/// Vertex-disjoint multilateral deadlock resolution plan returned by [`Clearinghouse::net_deadlocks`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NettingPlan {
    pub cycles: Vec<Vec<SwapStep>>,
    pub agents_resolved: usize,
}

/// Telemetry report returned by [`Clearinghouse::proclaim_jubilee`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JubileeReport {
    pub mode: JubileeMode,
    pub agents_affected: usize,
    pub total_karma_before: f64,
    pub total_karma_after: f64,
    pub karma_erased: f64,
}

/// Non-monetary Karma clearinghouse, Gale-Shapley matcher, cycle netter, and Jubilee engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clearinghouse {
    initial_karma: f64,
    demurrage_rate: f64,
    max_karma: f64,
    epoch: u64,
    balances: BTreeMap<String, f64>,
}

impl Clearinghouse {
    /// Construct and validate a [`Clearinghouse`].
    pub fn new(
        initial_karma: f64,
        demurrage_rate: f64,
        max_karma: f64,
    ) -> Result<Self, DerorError> {
        if !initial_karma.is_finite() || initial_karma < 0.0 {
            return Err(DerorError::InvalidInitialKarma(initial_karma));
        }
        if !demurrage_rate.is_finite() || !(0.0..1.0).contains(&demurrage_rate) {
            return Err(DerorError::InvalidDemurrageRate(demurrage_rate));
        }
        if !max_karma.is_finite() || max_karma <= 0.0 || initial_karma > max_karma {
            return Err(DerorError::InvalidMaxKarma {
                max: max_karma,
                initial: initial_karma,
            });
        }
        Ok(Self {
            initial_karma,
            demurrage_rate,
            max_karma,
            epoch: 0,
            balances: BTreeMap::new(),
        })
    }

    #[must_use]
    pub const fn initial_karma(&self) -> f64 {
        self.initial_karma
    }

    #[must_use]
    pub const fn demurrage_rate(&self) -> f64 {
        self.demurrage_rate
    }

    #[must_use]
    pub const fn max_karma(&self) -> f64 {
        self.max_karma
    }

    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Register a new agent initialized to `initial_karma`.
    pub fn register_agent(&mut self, agent_id: impl Into<String>) -> Result<(), DerorError> {
        let agent_id = agent_id.into();
        if agent_id.trim().is_empty() {
            return Err(DerorError::EmptyAgentId);
        }
        if self.balances.contains_key(&agent_id) {
            return Err(DerorError::DuplicateAgent(agent_id));
        }
        self.balances.insert(agent_id, self.initial_karma);
        Ok(())
    }

    /// Query current non-transferable Karma balance for `agent_id`.
    pub fn karma_balance(&self, agent_id: &str) -> Result<f64, DerorError> {
        self.balances
            .get(agent_id)
            .copied()
            .ok_or_else(|| DerorError::UnknownAgent(agent_id.to_owned()))
    }

    /// Credit Karma for yielding or completing under budget, capped at `max_karma`.
    pub fn credit_yield(&mut self, agent_id: &str, amount: f64) -> Result<f64, DerorError> {
        if !amount.is_finite() || amount < 0.0 {
            return Err(DerorError::InvalidYieldAmount(amount));
        }
        let Some(bal) = self.balances.get_mut(agent_id) else {
            return Err(DerorError::UnknownAgent(agent_id.to_owned()));
        };
        *bal = (*bal + amount).min(self.max_karma);
        Ok(*bal)
    }

    /// Advance one epoch, applying exponential demurrage `k_a <- k_a * (1 - delta)`.
    pub fn advance_epoch(&mut self) -> u64 {
        let retention = 1.0 - self.demurrage_rate;
        for bal in self.balances.values_mut() {
            *bal = (*bal * retention).clamp(0.0, self.max_karma);
        }
        self.epoch = self.epoch.saturating_add(1);
        self.epoch
    }

    fn resource_prefers(reqs: &[ResourceRequest], a: usize, b: usize) -> bool {
        // Strict ranking: (bid DESC, agent_id ASC)
        match reqs[b].bid.total_cmp(&reqs[a].bid) {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Greater => false,
            std::cmp::Ordering::Equal => reqs[a].agent_id < reqs[b].agent_id,
        }
    }

    /// Run agent-proposing constrained Deferred Acceptance and debit threshold clearing prices.
    pub fn match_resources(
        &mut self,
        requests: &[ResourceRequest],
        capacities: &BTreeMap<String, usize>,
    ) -> Result<MatchResult, DerorError> {
        for res_id in capacities.keys() {
            if res_id.trim().is_empty() {
                return Err(DerorError::EmptyResourceId);
            }
        }

        let mut seen_agents = HashSet::with_capacity(requests.len());
        for req in requests {
            if req.agent_id.trim().is_empty() {
                return Err(DerorError::EmptyAgentId);
            }
            if !seen_agents.insert(req.agent_id.as_str()) {
                return Err(DerorError::DuplicateAgentRequest(req.agent_id.clone()));
            }
            let Some(&bal) = self.balances.get(&req.agent_id) else {
                return Err(DerorError::UnknownAgent(req.agent_id.clone()));
            };
            if !req.bid.is_finite() || req.bid < 0.0 || req.bid > bal + 1e-12 {
                return Err(DerorError::InvalidBid {
                    agent: req.agent_id.clone(),
                    bid: req.bid,
                    balance: bal,
                });
            }
            let mut seen_prefs = HashSet::with_capacity(req.preferences.len());
            for pref in &req.preferences {
                if pref.trim().is_empty() {
                    return Err(DerorError::EmptyResourceId);
                }
                if !capacities.contains_key(pref) {
                    return Err(DerorError::UnknownResource {
                        agent: req.agent_id.clone(),
                        resource: pref.clone(),
                    });
                }
                if !seen_prefs.insert(pref.as_str()) {
                    return Err(DerorError::DuplicatePreference {
                        agent: req.agent_id.clone(),
                        resource: pref.clone(),
                    });
                }
            }
        }

        // Canonicalize request order by agent_id ASC for complete determinism.
        let mut sorted_reqs = requests.to_vec();
        for req in &mut sorted_reqs {
            let bal = self.balances[&req.agent_id];
            if req.bid > bal {
                req.bid = bal;
            }
        }
        sorted_reqs.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));

        let res_ids: Vec<String> = capacities.keys().cloned().collect();
        let res_index: HashMap<&str, usize> = res_ids
            .iter()
            .enumerate()
            .map(|(i, r)| (r.as_str(), i))
            .collect();
        let res_caps: Vec<usize> = res_ids.iter().map(|r| capacities[r]).collect();

        let n_req = sorted_reqs.len();
        let n_res = res_ids.len();
        let mut held: Vec<Vec<usize>> = vec![Vec::new(); n_res];
        let mut max_rejected_bid: Vec<Option<f64>> = vec![None; n_res];
        let mut next_choice = vec![0_usize; n_req];
        let mut free_queue: VecDeque<usize> = (0..n_req).collect();

        while let Some(a_idx) = free_queue.pop_front() {
            let choice_pos = next_choice[a_idx];
            if choice_pos >= sorted_reqs[a_idx].preferences.len() {
                continue;
            }
            next_choice[a_idx] += 1;
            let r_name = sorted_reqs[a_idx].preferences[choice_pos].as_str();
            let r_idx = res_index[r_name];
            let cap = res_caps[r_idx];

            if cap == 0 {
                let bid = sorted_reqs[a_idx].bid;
                max_rejected_bid[r_idx] =
                    Some(max_rejected_bid[r_idx].map_or(bid, |cur| cur.max(bid)));
                if next_choice[a_idx] < sorted_reqs[a_idx].preferences.len() {
                    free_queue.push_back(a_idx);
                }
                continue;
            }

            // Insert `a_idx` into `held[r_idx]` ordered by strict resource priority.
            let pos = held[r_idx]
                .iter()
                .position(|&existing| Self::resource_prefers(&sorted_reqs, a_idx, existing))
                .unwrap_or(held[r_idx].len());
            held[r_idx].insert(pos, a_idx);

            if held[r_idx].len() > cap {
                let evicted = held[r_idx].pop().expect("held must be non-empty");
                let ev_bid = sorted_reqs[evicted].bid;
                max_rejected_bid[r_idx] =
                    Some(max_rejected_bid[r_idx].map_or(ev_bid, |cur| cur.max(ev_bid)));
                if next_choice[evicted] < sorted_reqs[evicted].preferences.len() {
                    free_queue.push_back(evicted);
                }
            }
        }

        let mut clearing_prices = BTreeMap::new();
        for (r_idx, r_name) in res_ids.iter().enumerate() {
            clearing_prices.insert(r_name.clone(), max_rejected_bid[r_idx].unwrap_or(0.0));
        }

        let mut matched_flag = vec![false; n_req];
        let mut assignments = BTreeMap::new();
        let mut debits = BTreeMap::new();

        for (r_idx, r_name) in res_ids.iter().enumerate() {
            let price = max_rejected_bid[r_idx].unwrap_or(0.0);
            for &a_idx in &held[r_idx] {
                matched_flag[a_idx] = true;
                let agent_id = &sorted_reqs[a_idx].agent_id;
                let bal = self
                    .balances
                    .get_mut(agent_id)
                    .expect("agent balance must exist");
                *bal = (*bal - price).max(0.0);
                assignments.insert(agent_id.clone(), r_name.clone());
                debits.insert(agent_id.clone(), price);
            }
        }

        let mut unmatched_agents = Vec::new();
        for (a_idx, req) in sorted_reqs.iter().enumerate() {
            if !matched_flag[a_idx] {
                unmatched_agents.push(req.agent_id.clone());
            }
        }

        Ok(MatchResult {
            assignments,
            unmatched_agents,
            clearing_prices,
            debits,
        })
    }

    /// Detect and resolve wait-for deadlocks via Tarjan's SCC + maximal vertex-disjoint elementary cycle netting.
    pub fn net_deadlocks(
        &self,
        holdings: &BTreeMap<String, String>,
        wants: &BTreeMap<String, String>,
    ) -> Result<NettingPlan, DerorError> {
        let mut agent_set = BTreeMap::new();
        for (a, r) in holdings {
            if a.trim().is_empty() {
                return Err(DerorError::EmptyAgentId);
            }
            if r.trim().is_empty() {
                return Err(DerorError::EmptyResourceId);
            }
            agent_set.insert(a.clone(), ());
        }
        for (a, r) in wants {
            if a.trim().is_empty() {
                return Err(DerorError::EmptyAgentId);
            }
            if r.trim().is_empty() {
                return Err(DerorError::EmptyResourceId);
            }
            agent_set.insert(a.clone(), ());
        }

        let agents: Vec<String> = agent_set.into_keys().collect();
        let v_count = agents.len();
        if v_count < 2 {
            return Ok(NettingPlan {
                cycles: Vec::new(),
                agents_resolved: 0,
            });
        }

        // Map resource -> sorted list of holding agent indices.
        let mut holders_by_res: HashMap<&str, Vec<usize>> = HashMap::new();
        for (idx, a_id) in agents.iter().enumerate() {
            if let Some(held_res) = holdings.get(a_id) {
                holders_by_res
                    .entry(held_res.as_str())
                    .or_default()
                    .push(idx);
            }
        }

        // Directed wait-for graph: edge u -> v iff u != v and wants[u] == holdings[v]
        // (and u also holds a resource so u can participate in an atomic swap).
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); v_count];
        for (u, a_id) in agents.iter().enumerate() {
            if !holdings.contains_key(a_id) {
                continue;
            }
            if let Some(wanted_res) = wants.get(a_id) {
                if let Some(holders) = holders_by_res.get(wanted_res.as_str()) {
                    for &v in holders {
                        if u != v {
                            adj[u].push(v);
                        }
                    }
                }
            }
        }

        let sccs = tarjan_sccs(&adj);
        let mut chosen_vertex_cycles: Vec<Vec<usize>> = Vec::new();

        for mut scc in sccs {
            if scc.len() < 2 {
                continue;
            }
            scc.sort_unstable();
            let elem_cycles = enumerate_elementary_cycles_in_scc(&scc, &adj);
            let packed = pack_vertex_disjoint_cycles(&scc, &elem_cycles);
            chosen_vertex_cycles.extend(packed);
        }

        // Canonicalize each cycle to start at its lexicographically smallest agent index, then sort cycles.
        for cyc in &mut chosen_vertex_cycles {
            if let Some((min_pos, _)) = cyc.iter().enumerate().min_by_key(|&(_, &v)| v) {
                cyc.rotate_left(min_pos);
            }
        }
        chosen_vertex_cycles.sort();

        let mut agents_resolved = 0_usize;
        let mut plan_cycles = Vec::with_capacity(chosen_vertex_cycles.len());
        for cyc in chosen_vertex_cycles {
            agents_resolved += cyc.len();
            let mut steps = Vec::with_capacity(cyc.len());
            for &u in &cyc {
                let agent_id = agents[u].clone();
                let release_resource = holdings[&agent_id].clone();
                let acquire_resource = wants[&agent_id].clone();
                steps.push(SwapStep {
                    agent_id,
                    release_resource,
                    acquire_resource,
                });
            }
            plan_cycles.push(steps);
        }

        Ok(NettingPlan {
            cycles: plan_cycles,
            agents_resolved,
        })
    }

    /// Execute a Jubilee Karma reset (`reset_to_baseline` or `progressive_haircut`).
    pub fn proclaim_jubilee(
        &mut self,
        mode: JubileeMode,
        cap: Option<f64>,
        haircut_rate: f64,
    ) -> Result<JubileeReport, DerorError> {
        let total_before: f64 = self.balances.values().sum();
        let mut agents_affected = 0_usize;

        match mode {
            JubileeMode::ResetToBaseline => {
                for bal in self.balances.values_mut() {
                    if (*bal - self.initial_karma).abs() > 1e-15 {
                        agents_affected += 1;
                    }
                    *bal = self.initial_karma;
                }
            }
            JubileeMode::ProgressiveHaircut => {
                let Some(cap_val) = cap else {
                    return Err(DerorError::InvalidJubileeParams(
                        "cap must be provided for progressive_haircut mode",
                    ));
                };
                if !cap_val.is_finite() || cap_val < 0.0 {
                    return Err(DerorError::InvalidJubileeParams(
                        "cap must be finite and >= 0",
                    ));
                }
                if !haircut_rate.is_finite() || !(0.0..=1.0).contains(&haircut_rate) {
                    return Err(DerorError::InvalidJubileeParams(
                        "haircut_rate must be finite and in [0, 1]",
                    ));
                }
                for bal in self.balances.values_mut() {
                    let next = (bal.min(cap_val)
                        + (*bal - cap_val).max(0.0) * (1.0 - haircut_rate))
                        .clamp(0.0, self.max_karma);
                    if (*bal - next).abs() > 1e-15 {
                        agents_affected += 1;
                    }
                    *bal = next;
                }
            }
        }

        let total_after: f64 = self.balances.values().sum();
        Ok(JubileeReport {
            mode,
            agents_affected,
            total_karma_before: total_before,
            total_karma_after: total_after,
            karma_erased: total_before - total_after,
        })
    }
}

struct TarjanState<'a> {
    adj: &'a [Vec<usize>],
    index_counter: usize,
    indices: Vec<Option<usize>>,
    lowlink: Vec<usize>,
    on_stack: Vec<bool>,
    stack: Vec<usize>,
    sccs: Vec<Vec<usize>>,
}

impl<'a> TarjanState<'a> {
    fn strongconnect(&mut self, v: usize) {
        self.indices[v] = Some(self.index_counter);
        self.lowlink[v] = self.index_counter;
        self.index_counter += 1;
        self.stack.push(v);
        self.on_stack[v] = true;

        for &w in &self.adj[v] {
            if self.indices[w].is_none() {
                self.strongconnect(w);
                self.lowlink[v] = self.lowlink[v].min(self.lowlink[w]);
            } else if self.on_stack[w] {
                let idx_w = self.indices[w].expect("visited vertex has index");
                self.lowlink[v] = self.lowlink[v].min(idx_w);
            }
        }

        if Some(self.lowlink[v]) == self.indices[v] {
            let mut comp = Vec::new();
            while let Some(w) = self.stack.pop() {
                self.on_stack[w] = false;
                comp.push(w);
                if w == v {
                    break;
                }
            }
            self.sccs.push(comp);
        }
    }
}

fn tarjan_sccs(adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let n = adj.len();
    let mut st = TarjanState {
        adj,
        index_counter: 0,
        indices: vec![None; n],
        lowlink: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    for v in 0..n {
        if st.indices[v].is_none() {
            st.strongconnect(v);
        }
    }
    st.sccs
}

struct JohnsonCtx<'a> {
    sub_nodes: &'a [usize],
    sub_adj: &'a [Vec<usize>],
    blocked: Vec<bool>,
    b_list: Vec<Vec<usize>>,
    stack: Vec<usize>,
    cycles: &'a mut Vec<Vec<usize>>,
}

impl<'a> JohnsonCtx<'a> {
    fn unblock(&mut self, u: usize) {
        self.blocked[u] = false;
        let waiting = std::mem::take(&mut self.b_list[u]);
        for w in waiting {
            if self.blocked[w] {
                self.unblock(w);
            }
        }
    }

    fn circuit(&mut self, v: usize) -> bool {
        let mut found = false;
        self.stack.push(v);
        self.blocked[v] = true;

        for &w in &self.sub_adj[v] {
            if self.cycles.len() >= MAX_CYCLES_PER_SCC {
                break;
            }
            if w == 0 {
                let cyc: Vec<usize> = self.stack.iter().map(|&li| self.sub_nodes[li]).collect();
                self.cycles.push(cyc);
                found = true;
            } else if !self.blocked[w] && self.circuit(w) {
                found = true;
            }
        }

        if found {
            self.unblock(v);
        } else {
            for &w in &self.sub_adj[v] {
                if !self.b_list[w].contains(&v) {
                    self.b_list[w].push(v);
                }
            }
        }

        self.stack.pop();
        found
    }
}

fn enumerate_elementary_cycles_in_scc(scc: &[usize], adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut cycles = Vec::new();
    for start_pos in 0..scc.len() {
        if cycles.len() >= MAX_CYCLES_PER_SCC {
            break;
        }
        let sub_nodes = &scc[start_pos..];
        if sub_nodes.len() < 2 {
            break;
        }
        let k = sub_nodes.len();
        let mut global_to_local = HashMap::with_capacity(k);
        for (li, &gv) in sub_nodes.iter().enumerate() {
            global_to_local.insert(gv, li);
        }
        let mut sub_adj = vec![Vec::new(); k];
        for (li, &gv) in sub_nodes.iter().enumerate() {
            for &nbr in &adj[gv] {
                if let Some(&lnbr) = global_to_local.get(&nbr) {
                    sub_adj[li].push(lnbr);
                }
            }
        }

        let mut ctx = JohnsonCtx {
            sub_nodes,
            sub_adj: &sub_adj,
            blocked: vec![false; k],
            b_list: vec![Vec::new(); k],
            stack: Vec::new(),
            cycles: &mut cycles,
        };
        ctx.circuit(0);
    }
    cycles
}

struct PackingSearch<'a> {
    local_cycles: &'a [Vec<usize>],
    suffix_union_pop: &'a [usize],
    used: Vec<bool>,
    current_pick: Vec<usize>,
    best_pick: Vec<usize>,
    best_covered: usize,
    target_max: usize,
    visits: usize,
}

impl<'a> PackingSearch<'a> {
    fn dfs(&mut self, idx: usize, covered: usize) {
        if self.best_covered == self.target_max || self.visits >= MAX_BNB_VISITS {
            return;
        }
        self.visits += 1;

        if covered > self.best_covered {
            self.best_covered = covered;
            self.best_pick.clone_from(&self.current_pick);
            if self.best_covered == self.target_max {
                return;
            }
        }
        if idx >= self.local_cycles.len() {
            return;
        }
        // Upper bound: covered + remaining unused vertices that appear in any cycle >= idx.
        let optimistic = covered + self.suffix_union_pop[idx].min(self.target_max - covered);
        if optimistic <= self.best_covered {
            return;
        }

        let cyc = &self.local_cycles[idx];
        let disjoint = cyc.iter().all(|&v| !self.used[v]);
        if disjoint {
            for &v in cyc {
                self.used[v] = true;
            }
            self.current_pick.push(idx);
            self.dfs(idx + 1, covered + cyc.len());
            self.current_pick.pop();
            for &v in cyc {
                self.used[v] = false;
            }
        }
        self.dfs(idx + 1, covered);
    }
}

fn pack_vertex_disjoint_cycles(scc: &[usize], cycles: &[Vec<usize>]) -> Vec<Vec<usize>> {
    if cycles.is_empty() {
        return Vec::new();
    }
    let k = scc.len();
    let mut global_to_local = HashMap::with_capacity(k);
    for (li, &gv) in scc.iter().enumerate() {
        global_to_local.insert(gv, li);
    }

    // Sort candidate cycles by length DESC, then lexicographically ASC for determinism.
    let mut ordered_cycles = cycles.to_vec();
    ordered_cycles.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));

    let local_cycles: Vec<Vec<usize>> = ordered_cycles
        .iter()
        .map(|c| c.iter().map(|gv| global_to_local[gv]).collect())
        .collect();

    let m = local_cycles.len();
    let mut suffix_union_pop = vec![0_usize; m + 1];
    let mut seen = vec![false; k];
    let mut count = 0_usize;
    for idx in (0..m).rev() {
        for &v in &local_cycles[idx] {
            if !seen[v] {
                seen[v] = true;
                count += 1;
            }
        }
        suffix_union_pop[idx] = count;
    }

    let mut search = PackingSearch {
        local_cycles: &local_cycles,
        suffix_union_pop: &suffix_union_pop,
        used: vec![false; k],
        current_pick: Vec::new(),
        best_pick: Vec::new(),
        best_covered: 0,
        target_max: count,
        visits: 0,
    };
    search.dfs(0, 0);

    search
        .best_pick
        .into_iter()
        .map(|idx| ordered_cycles[idx].clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn splitmix64(mut x: u64) -> u64 {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    fn rand_u64(state: &mut u64) -> u64 {
        *state = state.wrapping_add(1);
        splitmix64(*state)
    }

    #[test]
    fn gale_shapley_zero_blocking_pairs_and_valid_debits() {
        let mut rng = 777_u64;
        for _trial in 0..80 {
            let mut ch = Clearinghouse::new(100.0, 0.05, 500.0).unwrap();
            let n_agents = 10;
            let resources = ["r0", "r1", "r2", "r3"];
            let mut caps = BTreeMap::new();
            for r in resources {
                caps.insert(r.to_owned(), ((rand_u64(&mut rng) % 3) + 1) as usize);
            }

            let mut reqs = Vec::new();
            for a in 0..n_agents {
                let id = format!("a{a:02}");
                ch.register_agent(&id).unwrap();
                let bid = ((rand_u64(&mut rng) % 10_001) as f64) / 100.0;
                // Deterministic Fisher-Yates shuffle of preferences subset
                let mut prefs: Vec<String> = resources.iter().map(|&s| s.to_owned()).collect();
                for i in (1..prefs.len()).rev() {
                    let j = (rand_u64(&mut rng) as usize) % (i + 1);
                    prefs.swap(i, j);
                }
                prefs.truncate(((rand_u64(&mut rng) % 4) + 1) as usize);
                reqs.push(ResourceRequest::new(id, prefs, bid).unwrap());
            }

            let res = ch.match_resources(&reqs, &caps).unwrap();

            // 1. Capacities never exceeded & balances non-negative & clearing price <= winning bid.
            let mut assigned_per_res: HashMap<&str, Vec<&ResourceRequest>> = HashMap::new();
            let req_by_id: HashMap<&str, &ResourceRequest> =
                reqs.iter().map(|r| (r.agent_id.as_str(), r)).collect();

            for (agent_id, res_id) in &res.assignments {
                let req = req_by_id[agent_id.as_str()];
                let price = res.clearing_prices[res_id];
                assert!(price <= req.bid + 1e-12);
                assert_eq!(res.debits[agent_id], price);
                assert!(ch.karma_balance(agent_id).unwrap() >= 0.0);
                assigned_per_res
                    .entry(res_id.as_str())
                    .or_default()
                    .push(req);
            }
            for (r, cap) in &caps {
                let count = assigned_per_res.get(r.as_str()).map_or(0, Vec::len);
                assert!(count <= *cap);
            }

            // 2. Brute-force check ZERO blocking pairs (agent, resource).
            for req in &reqs {
                let matched_res = res.assignments.get(&req.agent_id);
                let current_rank = matched_res.map_or(req.preferences.len(), |mr| {
                    req.preferences.iter().position(|p| p == mr).unwrap()
                });

                for better_res in &req.preferences[..current_rank] {
                    let cap = caps[better_res];
                    let holders = assigned_per_res
                        .get(better_res.as_str())
                        .cloned()
                        .unwrap_or_default();
                    // Since req strictly prefers `better_res`, stability requires `better_res` to be full
                    // AND strictly prefer every current holder over `req`.
                    assert_eq!(holders.len(), cap, "unfilled preferred resource blocks!");
                    for holder in holders {
                        let holder_wins = holder.bid > req.bid
                            || (holder.bid == req.bid && holder.agent_id < req.agent_id);
                        assert!(
                            holder_wins,
                            "blocking pair ({}, {better_res}) against holder {}",
                            req.agent_id, holder.agent_id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn cycle_netting_disjoint_closed_and_maximal() {
        let ch = Clearinghouse::new(100.0, 0.05, 500.0).unwrap();
        // Construct a 4-cycle (a0->a1->a2->a3->a0) plus an overlapping 2-cycle (a0<->a1) via shared wanted lock,
        // plus an independent 2-cycle (b0<->b1) and a non-cyclic tail (t0->a0).
        let holdings = BTreeMap::from([
            ("a0".into(), "L0".into()),
            ("a1".into(), "L1".into()),
            ("a2".into(), "L2".into()),
            ("a3".into(), "L3".into()),
            ("b0".into(), "R0".into()),
            ("b1".into(), "R1".into()),
            ("t0".into(), "LT".into()),
        ]);
        let wants = BTreeMap::from([
            ("a0".into(), "L1".into()),
            ("a1".into(), "L2".into()),
            ("a2".into(), "L3".into()),
            ("a3".into(), "L0".into()),
            ("b0".into(), "R1".into()),
            ("b1".into(), "R0".into()),
            ("t0".into(), "L0".into()),
        ]);

        let plan = ch.net_deadlocks(&holdings, &wants).unwrap();
        assert_eq!(plan.agents_resolved, 6);
        assert_eq!(plan.cycles.len(), 2);

        let mut seen_agents = HashSet::new();
        for cyc in &plan.cycles {
            assert!(cyc.len() >= 2);
            for i in 0..cyc.len() {
                let cur = &cyc[i];
                let nxt = &cyc[(i + 1) % cyc.len()];
                assert!(seen_agents.insert(cur.agent_id.clone()));
                assert_eq!(cur.release_resource, holdings[&cur.agent_id]);
                assert_eq!(cur.acquire_resource, wants[&cur.agent_id]);
                assert_eq!(cur.acquire_resource, nxt.release_resource);
            }
        }
    }

    #[test]
    fn demurrage_and_jubilee_bound_long_run_karma() {
        let mut ch = Clearinghouse::new(100.0, 0.05, 500.0).unwrap();
        ch.register_agent("whale").unwrap();
        ch.register_agent("idle").unwrap();

        for epoch in 1..=1_000 {
            ch.credit_yield("whale", 40.0).unwrap();
            ch.advance_epoch();
            if epoch % 250 == 0 {
                let rep = ch
                    .proclaim_jubilee(JubileeMode::ProgressiveHaircut, Some(150.0), 0.5)
                    .unwrap();
                assert!(rep.karma_erased >= 0.0);
            }
            let w = ch.karma_balance("whale").unwrap();
            let i = ch.karma_balance("idle").unwrap();
            assert!((0.0..=500.0).contains(&w));
            assert!((0.0..=500.0).contains(&i));
        }
        assert_eq!(ch.epoch(), 1_000);
    }
}
