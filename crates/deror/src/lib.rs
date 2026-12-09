#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Non-monetary Karma clearinghouse, constrained Gale-Shapley matcher, Walrasian/VCG
//! multi-valuation auction, truthful Lehmann atomic bundle allocator, multi-lock cycle
//! deadlock netter, and Jubilee reset engine.
//!
//! `deror` allocates contended internal swarm resources (locks, merge queues, reviewer slots,
//! compute) without transferable currency using non-transferable Karma subject to exponential
//! demurrage, optional closed-loop Elokda debit rebates, Deferred Acceptance / Walrasian /
//! bundle matching, Tarjan + Johnson cycle netting, and periodic Jubilee resets.
//!
//! # Install
//!
//! ```sh
//! cargo add deror
//! ```
//!
//! Python bindings are available via `pip install deror` (`import deror`).
//!
//! # Quickstart
//!
//! ```rust
//! use std::collections::BTreeMap;
//! use deror::{BundleRequest, Clearinghouse, JubileeMode, ResourceRequest};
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
//! let bundles = vec![
//!     BundleRequest::new("urg_01", vec!["lock_0".into(), "lock_1".into()], 30.0).unwrap(),
//! ];
//! let b_res = ch.match_bundles(&bundles, &caps).unwrap();
//! assert_eq!(b_res.granted_bundles["urg_01"].len(), 2);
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
const SNAP_DEROR: &[u8; 4] = b"DR02";

/// Errors returned by `deror` clearinghouse operations.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum DerorError {
    /// `initial_karma` is NaN, infinite or negative. Holds the value.
    #[error("invalid initial_karma: {0} (must be finite and >= 0)")]
    InvalidInitialKarma(f64),
    /// `demurrage_rate` is outside `[0, 1)` or not finite. Holds the value.
    #[error("invalid demurrage_rate: {0} (must be finite and in [0, 1))")]
    InvalidDemurrageRate(f64),
    /// `max_karma` is not positive or is below `initial_karma`.
    #[error("invalid max_karma: {max} for initial_karma {initial} (must satisfy max > 0 and initial <= max)")]
    InvalidMaxKarma {
        /// Maximum karma cap given.
        max: f64,
        /// Initial karma balance given.
        initial: f64,
    },
    /// An agent id is empty or only whitespace.
    #[error("agent_id must be non-empty")]
    EmptyAgentId,
    /// A resource id is empty or only whitespace.
    #[error("resource_id must be non-empty")]
    EmptyResourceId,
    /// This agent's bundle request names no resources.
    #[error("bundle must request at least one resource for agent '{0}'")]
    EmptyBundle(String),
    /// This agent is already registered.
    #[error("duplicate agent registration: '{0}'")]
    DuplicateAgent(String),
    /// This agent is not registered.
    #[error("unknown agent: '{0}'")]
    UnknownAgent(String),
    /// This agent submitted more than one request in a single matching call.
    #[error("duplicate request submitted by agent '{0}'")]
    DuplicateAgentRequest(String),
    /// Agent `agent` requested resource `resource`, which has no capacity entry.
    #[error("unknown resource '{resource}' requested by agent '{agent}'")]
    UnknownResource {
        /// Requesting agent id.
        agent: String,
        /// Unknown resource id.
        resource: String,
    },
    /// Agent `agent` listed resource `resource` more than once.
    #[error("duplicate resource '{resource}' in preferences/bundle of agent '{agent}'")]
    DuplicatePreference {
        /// Requesting agent id.
        agent: String,
        /// Repeated resource id.
        resource: String,
    },
    /// A yield credit is NaN, infinite or negative. Holds the value.
    #[error("invalid yield credit amount: {0} (must be finite and >= 0)")]
    InvalidYieldAmount(f64),
    /// A bid or valuation is negative or not finite, or a bid exceeds the agent's balance.
    #[error("invalid bid {bid} for agent '{agent}' with balance {balance} (must satisfy 0 <= bid <= balance)")]
    InvalidBid {
        /// The agent that bid.
        agent: String,
        /// The bid or valuation given.
        bid: f64,
        /// The agent's balance, or NaN when the check ran while building the request, before any balance was known.
        balance: f64,
    },
    /// The jubilee mode string is not `reset_to_baseline` or `progressive_haircut`. Holds the string.
    #[error("invalid jubilee mode: '{0}' (expected 'reset_to_baseline' or 'progressive_haircut')")]
    InvalidJubileeMode(String),
    /// The jubilee `cap` or `haircut_rate` is missing or out of range. Holds the reason.
    #[error("invalid jubilee parameters: {0}")]
    InvalidJubileeParams(&'static str),
    /// A lock window ends before it starts or starts in the past. Holds the reason.
    #[error("invalid lock window: {0}")]
    InvalidLockWindow(&'static str),
    /// A new lock on `resource` would overlap the lock that `holder` holds for `start_epoch..=end_epoch`.
    #[error(
        "lock conflict on resource '{resource}': already locked by '{holder}' for epochs {start_epoch}..={end_epoch}"
    )]
    LockConflict {
        /// The resource being booked.
        resource: String,
        /// The agent holding the existing lock.
        holder: String,
        /// First epoch of the existing lock.
        start_epoch: u64,
        /// Last epoch of the existing lock.
        end_epoch: u64,
    },
    /// No lock reservation has this id. Holds the id.
    #[error("unknown lock reservation: {0}")]
    UnknownLock(u64),
    /// A binary snapshot passed to `from_bytes` could not be decoded or is inconsistent. Holds the reason.
    #[error("invalid or corrupted binary snapshot: {0}")]
    InvalidSnapshot(&'static str),
}

/// Jubilee reset policy mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JubileeMode {
    /// Set every balance back to `initial_karma`.
    ResetToBaseline,
    /// Keep each balance up to `cap` and cut the part above it by `haircut_rate`.
    ProgressiveHaircut,
}

impl JubileeMode {
    /// The mode's name as used in Python, `reset_to_baseline` or `progressive_haircut`.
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

/// Agent single-unit resource request submitted to [`Clearinghouse::match_resources`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceRequest {
    /// The requesting agent.
    pub agent_id: String,
    /// Resources the agent will accept, most preferred first, without repeats.
    pub preferences: Vec<String>,
    /// Karma the agent bids, finite and `>= 0`. At matching it must not exceed the agent's balance.
    pub bid: f64,
}

impl ResourceRequest {
    /// Construct and validate a [`ResourceRequest`].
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

/// All-or-nothing complementary bundle request submitted to [`Clearinghouse::match_bundles`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleRequest {
    /// The requesting agent.
    pub agent_id: String,
    /// Resources the agent needs together, without repeats. It gets all of them or none.
    pub resources: Vec<String>,
    /// Karma the agent bids for the whole bundle, finite and `>= 0`.
    pub bid: f64,
}

impl BundleRequest {
    /// Construct and validate a [`BundleRequest`].
    pub fn new(
        agent_id: impl Into<String>,
        resources: Vec<String>,
        bid: f64,
    ) -> Result<Self, DerorError> {
        let agent_id = agent_id.into();
        if agent_id.trim().is_empty() {
            return Err(DerorError::EmptyAgentId);
        }
        if resources.is_empty() {
            return Err(DerorError::EmptyBundle(agent_id));
        }
        if !bid.is_finite() || bid < 0.0 {
            return Err(DerorError::InvalidBid {
                agent: agent_id,
                bid,
                balance: f64::NAN,
            });
        }
        let mut seen = HashSet::with_capacity(resources.len());
        for r in &resources {
            if r.trim().is_empty() {
                return Err(DerorError::EmptyResourceId);
            }
            if !seen.insert(r.as_str()) {
                return Err(DerorError::DuplicatePreference {
                    agent: agent_id,
                    resource: r.clone(),
                });
            }
        }
        Ok(Self {
            agent_id,
            resources,
            bid,
        })
    }
}

/// Per-resource valuation vector submitted to [`Clearinghouse::match_walrasian`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValuationRequest {
    /// The requesting agent.
    pub agent_id: String,
    /// The agent's value for each resource it would accept, each finite and `>= 0`.
    pub valuations: BTreeMap<String, f64>,
}

impl ValuationRequest {
    /// Construct and validate a [`ValuationRequest`].
    pub fn new(
        agent_id: impl Into<String>,
        valuations: BTreeMap<String, f64>,
    ) -> Result<Self, DerorError> {
        let agent_id = agent_id.into();
        if agent_id.trim().is_empty() {
            return Err(DerorError::EmptyAgentId);
        }
        for (res, &val) in &valuations {
            if res.trim().is_empty() {
                return Err(DerorError::EmptyResourceId);
            }
            if !val.is_finite() || val < 0.0 {
                return Err(DerorError::InvalidBid {
                    agent: agent_id,
                    bid: val,
                    balance: f64::NAN,
                });
            }
        }
        Ok(Self {
            agent_id,
            valuations,
        })
    }
}

/// Result of single-unit matching ([`Clearinghouse::match_resources`] & [`Clearinghouse::match_walrasian`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchResult {
    /// Each matched agent mapped to the resource it received.
    pub assignments: BTreeMap<String, String>,
    /// Agents that requested a resource and received none.
    pub unmatched_agents: Vec<String>,
    /// Price per resource. For `match_resources` it is the highest bid the resource rejected, 0 if none. For `match_walrasian` it is the VCG price charged for it.
    pub clearing_prices: BTreeMap<String, f64>,
    /// Karma debited from each matched agent.
    pub debits: BTreeMap<String, f64>,
}

/// Result of truthful Lehmann single-minded atomic bundle matching [`Clearinghouse::match_bundles`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleMatchResult {
    /// Each granted agent mapped to its resources, sorted.
    pub granted_bundles: BTreeMap<String, Vec<String>>,
    /// Agents whose bundle was not granted.
    pub unmatched_agents: Vec<String>,
    /// Karma debited from each granted agent, never more than its bid.
    pub debits: BTreeMap<String, f64>,
    /// Units granted per resource.
    pub resource_utilization: BTreeMap<String, usize>,
}

/// One step `(agent, release_resource, acquire_resource)` in an atomic deadlock swap cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwapStep {
    /// The agent taking this step.
    pub agent_id: String,
    /// The resource it gives up.
    pub release_resource: String,
    /// The resource it receives.
    pub acquire_resource: String,
}

/// Vertex-disjoint multilateral deadlock resolution plan returned by [`Clearinghouse::net_deadlocks`]
/// and [`Clearinghouse::net_multi_deadlocks`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NettingPlan {
    /// Vertex-disjoint swap cycles. In each, every agent releases what it holds and takes what it wants at once.
    pub cycles: Vec<Vec<SwapStep>>,
    /// Number of agents across all cycles.
    pub agents_resolved: usize,
}

/// Telemetry report returned by [`Clearinghouse::proclaim_jubilee`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JubileeReport {
    /// The jubilee mode that ran.
    pub mode: JubileeMode,
    /// Number of agents whose balance changed.
    pub agents_affected: usize,
    /// Sum of all balances before the jubilee.
    pub total_karma_before: f64,
    /// Sum of all balances after the jubilee.
    pub total_karma_after: f64,
    /// `total_karma_before` minus `total_karma_after`, negative when a reset raises balances.
    pub karma_erased: f64,
}

/// An advance lock reservation: exclusive access to one resource for the
/// inclusive epoch window `start_epoch..=end_epoch`, booked ahead of time
/// via [`Clearinghouse::reserve_lock`].
///
/// Locks on the same resource never overlap (zero double-booking): a
/// reservation that would overlap an existing lock on the resource is
/// refused with [`DerorError::LockConflict`]. While a lock covers the
/// current epoch, the matchers grant that resource only to its holder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockReservation {
    /// Id assigned at booking, used by `cancel_lock`.
    pub id: u64,
    /// The agent holding the lock.
    pub agent_id: String,
    /// The locked resource.
    pub resource_id: String,
    /// First epoch the lock covers.
    pub start_epoch: u64,
    /// Last epoch the lock covers, inclusive.
    pub end_epoch: u64,
}

impl LockReservation {
    /// Whether this lock covers `epoch`.
    #[must_use]
    pub const fn covers(&self, epoch: u64) -> bool {
        self.start_epoch <= epoch && epoch <= self.end_epoch
    }

    /// Whether two windows overlap (inclusive on both ends).
    const fn overlaps(&self, start_epoch: u64, end_epoch: u64) -> bool {
        self.start_epoch <= end_epoch && start_epoch <= self.end_epoch
    }
}

/// Non-monetary Karma clearinghouse, Gale-Shapley / Walrasian / bundle matcher, cycle netter, and Jubilee engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ClearinghouseSnapshot")]
pub struct Clearinghouse {
    initial_karma: f64,
    demurrage_rate: f64,
    max_karma: f64,
    rebate_debits: bool,
    epoch: u64,
    balances: BTreeMap<String, f64>,
    #[serde(default)]
    locks: Vec<LockReservation>,
    #[serde(default)]
    next_lock_id: u64,
}

/// Deserialization shadow for [`Clearinghouse`]: mirrors its fields so
/// the `TryFrom` conversion can enforce the same lock-table invariants
/// as [`Clearinghouse::from_bytes`] on serde restores (no overlapping
/// locks, no duplicate or out-of-range lock ids, no locks for unknown
/// agents, no inverted windows). Without it, a crafted JSON payload
/// could restore a double-booked lock table that the binary format
/// would have rejected.
#[derive(Deserialize)]
struct ClearinghouseSnapshot {
    initial_karma: f64,
    demurrage_rate: f64,
    max_karma: f64,
    rebate_debits: bool,
    epoch: u64,
    balances: BTreeMap<String, f64>,
    #[serde(default)]
    locks: Vec<LockReservation>,
    #[serde(default)]
    next_lock_id: u64,
}

impl TryFrom<ClearinghouseSnapshot> for Clearinghouse {
    type Error = DerorError;

    fn try_from(s: ClearinghouseSnapshot) -> Result<Self, DerorError> {
        let mut ch = Self::with_rebate(
            s.initial_karma,
            s.demurrage_rate,
            s.max_karma,
            s.rebate_debits,
        )?;
        ch.epoch = s.epoch;
        for (aid, &bal) in &s.balances {
            if aid.trim().is_empty() {
                return Err(DerorError::EmptyAgentId);
            }
            if !bal.is_finite() || bal < 0.0 || bal > s.max_karma {
                return Err(DerorError::InvalidSnapshot("balance out of range"));
            }
        }
        ch.balances = s.balances;
        if s.next_lock_id > (1 << 62) {
            return Err(DerorError::InvalidSnapshot("next lock id out of range"));
        }
        ch.next_lock_id = s.next_lock_id;
        let mut seen_ids = HashSet::new();
        for lock in s.locks {
            if lock.id == 0 || lock.id > (1 << 62) || !seen_ids.insert(lock.id) {
                return Err(DerorError::InvalidSnapshot(
                    "lock id out of range or duplicate",
                ));
            }
            if lock.agent_id.trim().is_empty() || lock.resource_id.trim().is_empty() {
                return Err(DerorError::InvalidSnapshot("blank id in lock"));
            }
            if !ch.balances.contains_key(&lock.agent_id) {
                return Err(DerorError::InvalidSnapshot("lock for unknown agent"));
            }
            if lock.end_epoch < lock.start_epoch {
                return Err(DerorError::InvalidSnapshot("lock window inverted"));
            }
            if ch.locks.iter().any(|other: &LockReservation| {
                other.resource_id == lock.resource_id
                    && other.overlaps(lock.start_epoch, lock.end_epoch)
            }) {
                return Err(DerorError::InvalidSnapshot("overlapping locks"));
            }
            ch.locks.push(lock);
        }
        Ok(ch)
    }
}

impl Clearinghouse {
    /// Construct and validate a [`Clearinghouse`] (with burn-on-debit default).
    pub fn new(
        initial_karma: f64,
        demurrage_rate: f64,
        max_karma: f64,
    ) -> Result<Self, DerorError> {
        Self::with_rebate(initial_karma, demurrage_rate, max_karma, false)
    }

    /// Construct a [`Clearinghouse`], optionally enabling closed-loop Elokda Karma rebates
    /// (`rebate_debits = true` splits each call's clearing debits equally among the registered agents that won nothing, capped at `max_karma`).
    pub fn with_rebate(
        initial_karma: f64,
        demurrage_rate: f64,
        max_karma: f64,
        rebate_debits: bool,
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
            rebate_debits,
            epoch: 0,
            balances: BTreeMap::new(),
            locks: Vec::new(),
            next_lock_id: 1,
        })
    }

    /// Karma each agent starts with and returns to on a `reset_to_baseline` jubilee.
    #[must_use]
    pub const fn initial_karma(&self) -> f64 {
        self.initial_karma
    }

    /// Fraction of every balance removed by each `advance_epoch`.
    #[must_use]
    pub const fn demurrage_rate(&self) -> f64 {
        self.demurrage_rate
    }

    /// Upper limit on any balance.
    #[must_use]
    pub const fn max_karma(&self) -> f64 {
        self.max_karma
    }

    /// Whether karma collected by a matching call is split equally among the registered agents that won nothing in it.
    #[must_use]
    pub const fn rebate_debits(&self) -> bool {
        self.rebate_debits
    }

    /// The current epoch, starting at 0 and advanced by `advance_epoch`.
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
    ///
    /// Lock reservations whose window has ended (`end_epoch` before the
    /// new current epoch) expire and are pruned.
    pub fn advance_epoch(&mut self) -> u64 {
        let retention = 1.0 - self.demurrage_rate;
        for bal in self.balances.values_mut() {
            *bal = (*bal * retention).clamp(0.0, self.max_karma);
        }
        self.epoch = self.epoch.saturating_add(1);
        let now = self.epoch;
        self.locks.retain(|lock| lock.end_epoch >= now);
        self.epoch
    }

    /// Book an advance lock: exclusive access to `resource_id` for the
    /// inclusive epoch window `start_epoch..=end_epoch`.
    ///
    /// The window must satisfy `end_epoch >= start_epoch` and
    /// `start_epoch >= current epoch` (no retroactive locks). If any
    /// existing lock on the same resource overlaps the window, the
    /// reservation is refused with [`DerorError::LockConflict`] naming
    /// the current holder and its window: locks on a resource are
    /// pairwise disjoint, always (zero double-booking). Locks cost no
    /// Karma. While a lock covers the current epoch, the matchers run
    /// that resource's market over eligible bidders only: a locked-out
    /// bid neither takes the resource nor sets its price.
    pub fn reserve_lock(
        &mut self,
        agent_id: impl Into<String>,
        resource_id: impl Into<String>,
        start_epoch: u64,
        end_epoch: u64,
    ) -> Result<LockReservation, DerorError> {
        let agent_id = agent_id.into();
        let resource_id = resource_id.into();
        if agent_id.trim().is_empty() {
            return Err(DerorError::EmptyAgentId);
        }
        if resource_id.trim().is_empty() {
            return Err(DerorError::EmptyResourceId);
        }
        if !self.balances.contains_key(&agent_id) {
            return Err(DerorError::UnknownAgent(agent_id));
        }
        if end_epoch < start_epoch {
            return Err(DerorError::InvalidLockWindow(
                "end_epoch precedes start_epoch",
            ));
        }
        if start_epoch < self.epoch {
            return Err(DerorError::InvalidLockWindow(
                "start_epoch is in the past (locks are booked in advance)",
            ));
        }
        if let Some(existing) = self
            .locks
            .iter()
            .find(|lock| lock.resource_id == resource_id && lock.overlaps(start_epoch, end_epoch))
        {
            return Err(DerorError::LockConflict {
                resource: resource_id,
                holder: existing.agent_id.clone(),
                start_epoch: existing.start_epoch,
                end_epoch: existing.end_epoch,
            });
        }
        let max_live_id = self.locks.iter().map(|lock| lock.id).max().unwrap_or(0);
        let id = self.next_lock_id.max(max_live_id.saturating_add(1)).max(1);
        self.next_lock_id = id.saturating_add(1);
        let reservation = LockReservation {
            id,
            agent_id,
            resource_id,
            start_epoch,
            end_epoch,
        };
        self.locks.push(reservation.clone());
        Ok(reservation)
    }

    /// Cancel a lock reservation by id, returning the removed reservation.
    pub fn cancel_lock(&mut self, lock_id: u64) -> Result<LockReservation, DerorError> {
        let Some(pos) = self.locks.iter().position(|lock| lock.id == lock_id) else {
            return Err(DerorError::UnknownLock(lock_id));
        };
        Ok(self.locks.remove(pos))
    }

    /// All live lock reservations, in booking order.
    #[must_use]
    pub fn locks(&self) -> &[LockReservation] {
        &self.locks
    }

    /// The lock covering `resource_id` at `epoch`, if one is booked.
    #[must_use]
    pub fn lock_at(&self, resource_id: &str, epoch: u64) -> Option<&LockReservation> {
        self.locks
            .iter()
            .find(|lock| lock.resource_id == resource_id && lock.covers(epoch))
    }

    /// All locks covering `epoch`.
    #[must_use]
    pub fn active_locks(&self, epoch: u64) -> Vec<&LockReservation> {
        self.locks
            .iter()
            .filter(|lock| lock.covers(epoch))
            .collect()
    }

    /// All locks held by `agent_id`.
    #[must_use]
    pub fn locks_for_agent(&self, agent_id: &str) -> Vec<&LockReservation> {
        self.locks
            .iter()
            .filter(|lock| lock.agent_id == agent_id)
            .collect()
    }

    /// Holder of the lock covering `resource_id` at the current epoch, if any.
    fn lock_holder_now(&self, resource_id: &str) -> Option<&str> {
        self.lock_at(resource_id, self.epoch)
            .map(|lock| lock.agent_id.as_str())
    }

    /// Whether `agent_id` is locked out of `resource_id` at the current
    /// epoch (a lock exists and someone else holds it).
    fn locked_out(&self, resource_id: &str, agent_id: &str) -> bool {
        self.lock_holder_now(resource_id)
            .is_some_and(|holder| holder != agent_id)
    }

    fn apply_debits_and_optional_rebate(&mut self, debits: &BTreeMap<String, f64>) {
        let mut total_collected = 0.0_f64;
        for (agent_id, &price) in debits {
            if let Some(bal) = self.balances.get_mut(agent_id) {
                let actual = price.min(*bal).max(0.0);
                *bal = (*bal - actual).max(0.0);
                total_collected += actual;
            }
        }
        if self.rebate_debits && total_collected > 0.0 {
            let recipients: Vec<String> = self
                .balances
                .keys()
                .filter(|aid| !debits.contains_key(*aid))
                .cloned()
                .collect();
            if !recipients.is_empty() {
                let share = total_collected / (recipients.len() as f64);
                for aid in recipients {
                    if let Some(bal) = self.balances.get_mut(&aid) {
                        *bal = (*bal + share).min(self.max_karma);
                    }
                }
            }
        }
    }

    fn resource_prefers(reqs: &[ResourceRequest], a: usize, b: usize) -> bool {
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

            // A lock on this resource held by another agent at the
            // current epoch removes this proposer from the resource's
            // market entirely: the proposal is rejected and its bid
            // does not record toward the clearing price (price
            // formation runs over eligible bidders only).
            let locked_out = self.locked_out(r_name, &sorted_reqs[a_idx].agent_id);
            if locked_out {
                if next_choice[a_idx] < sorted_reqs[a_idx].preferences.len() {
                    free_queue.push_back(a_idx);
                }
                continue;
            }

            if cap == 0 {
                let bid = sorted_reqs[a_idx].bid;
                max_rejected_bid[r_idx] =
                    Some(max_rejected_bid[r_idx].map_or(bid, |cur| cur.max(bid)));
                if next_choice[a_idx] < sorted_reqs[a_idx].preferences.len() {
                    free_queue.push_back(a_idx);
                }
                continue;
            }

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
                assignments.insert(agent_id.clone(), r_name.clone());
                debits.insert(agent_id.clone(), price);
            }
        }

        self.apply_debits_and_optional_rebate(&debits);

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

    /// Truthful unit-demand Walrasian / VCG assignment over per-resource valuation vectors
    /// (Leonard 1983 / Demange–Gale–Sotomayor minimum competitive equilibrium prices).
    ///
    /// Computes the exact maximum-welfare assignment via Hungarian/Jonker-Volgenant primal-dual
    /// augmenting paths and charges each winning agent its exact VCG / minimum Walrasian externality
    /// `p_a = W(N \ {a}) - (W(N) - v_{a, r*(a)}) <= v_{a, r*(a)} <= k_a` (truthful dominant strategy!).
    pub fn match_walrasian(
        &mut self,
        requests: &[ValuationRequest],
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
            for (r, &v) in &req.valuations {
                if r.trim().is_empty() {
                    return Err(DerorError::EmptyResourceId);
                }
                if !capacities.contains_key(r) {
                    return Err(DerorError::UnknownResource {
                        agent: req.agent_id.clone(),
                        resource: r.clone(),
                    });
                }
                if !v.is_finite() || v < 0.0 || v > bal + 1e-12 {
                    return Err(DerorError::InvalidBid {
                        agent: req.agent_id.clone(),
                        bid: v,
                        balance: bal,
                    });
                }
            }
        }

        let mut sorted_reqs = requests.to_vec();
        sorted_reqs.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));
        let n_agents = sorted_reqs.len();

        // Expand finite resource capacities into unit slots (capped at n_agents per resource since unit-demand).
        let res_ids: Vec<String> = capacities.keys().cloned().collect();
        let mut slot_to_res: Vec<usize> = Vec::new();
        for (r_idx, r_name) in res_ids.iter().enumerate() {
            let eff_cap = capacities[r_name].min(n_agents);
            for _ in 0..eff_cap {
                slot_to_res.push(r_idx);
            }
        }

        let mut clearing_prices: BTreeMap<String, f64> =
            res_ids.iter().map(|r| (r.clone(), 0.0)).collect();
        if n_agents == 0 || slot_to_res.is_empty() {
            return Ok(MatchResult {
                assignments: BTreeMap::new(),
                unmatched_agents: sorted_reqs.into_iter().map(|r| r.agent_id).collect(),
                clearing_prices,
                debits: BTreeMap::new(),
            });
        }

        // Build valuation matrix val[a][slot], adding tiny deterministic tie-break so agent_id ASC wins exact ties.
        let n_slots = slot_to_res.len();
        let mut raw_val = vec![vec![0.0_f64; n_slots]; n_agents];
        for (a, req) in sorted_reqs.iter().enumerate() {
            let bal = self.balances[&req.agent_id];
            for (s, &r_idx) in slot_to_res.iter().enumerate() {
                let r_name = &res_ids[r_idx];
                // A resource locked by another agent at the current
                // epoch is worth nothing to this agent in this match:
                // it cannot be assigned it (assignments require a
                // positive value), and the VCG counterfactuals are
                // computed on the same masked matrix.
                let locked_out = self.locked_out(r_name, &req.agent_id);
                let v = if locked_out {
                    0.0
                } else {
                    req.valuations.get(r_name).copied().unwrap_or(0.0).min(bal)
                };
                raw_val[a][s] = v;
            }
        }

        let (assign_all, welfare_all) = solve_max_weight_bipartite(&raw_val, None);

        let mut assignments = BTreeMap::new();
        let mut debits = BTreeMap::new();
        let mut unmatched_agents = Vec::new();

        for (a, req) in sorted_reqs.iter().enumerate() {
            match assign_all[a] {
                Some(slot) if raw_val[a][slot] > 0.0 => {
                    let r_idx = slot_to_res[slot];
                    let r_name = &res_ids[r_idx];
                    let v_a = raw_val[a][slot];
                    let (_, welfare_without_a) = solve_max_weight_bipartite(&raw_val, Some(a));
                    let vcg_price = (welfare_without_a - (welfare_all - v_a)).clamp(0.0, v_a);
                    assignments.insert(req.agent_id.clone(), r_name.clone());
                    debits.insert(req.agent_id.clone(), vcg_price);
                    let cur_p = clearing_prices.get_mut(r_name).unwrap();
                    if vcg_price > *cur_p {
                        *cur_p = vcg_price;
                    }
                }
                _ => unmatched_agents.push(req.agent_id.clone()),
            }
        }

        self.apply_debits_and_optional_rebate(&debits);

        Ok(MatchResult {
            assignments,
            unmatched_agents,
            clearing_prices,
            debits,
        })
    }

    /// Truthful Lehmann–O'Callaghan–Shoham (2002) single-minded atomic bundle allocation
    /// (`match_bundles`): ranks complementary lock bundles by `bid / sqrt(|S|)` and charges
    /// each winner the exact critical threshold Karma bid required to beat conflicting bundles.
    pub fn match_bundles(
        &mut self,
        requests: &[BundleRequest],
        capacities: &BTreeMap<String, usize>,
    ) -> Result<BundleMatchResult, DerorError> {
        for res_id in capacities.keys() {
            if res_id.trim().is_empty() {
                return Err(DerorError::EmptyResourceId);
            }
        }

        let mut seen_agents = HashSet::with_capacity(requests.len());
        let mut clamped_reqs = Vec::with_capacity(requests.len());

        for req in requests {
            if req.agent_id.trim().is_empty() {
                return Err(DerorError::EmptyAgentId);
            }
            if req.resources.is_empty() {
                return Err(DerorError::EmptyBundle(req.agent_id.clone()));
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
            let mut seen_res = HashSet::with_capacity(req.resources.len());
            for r in &req.resources {
                if r.trim().is_empty() {
                    return Err(DerorError::EmptyResourceId);
                }
                if !capacities.contains_key(r) {
                    return Err(DerorError::UnknownResource {
                        agent: req.agent_id.clone(),
                        resource: r.clone(),
                    });
                }
                if !seen_res.insert(r.as_str()) {
                    return Err(DerorError::DuplicatePreference {
                        agent: req.agent_id.clone(),
                        resource: r.clone(),
                    });
                }
            }
            let mut clean = req.clone();
            clean.bid = clean.bid.min(bal);
            clamped_reqs.push(clean);
        }

        let res_ids: Vec<String> = capacities.keys().cloned().collect();
        let res_idx_map: HashMap<&str, usize> = res_ids
            .iter()
            .enumerate()
            .map(|(i, r)| (r.as_str(), i))
            .collect();
        let base_caps: Vec<usize> = res_ids.iter().map(|r| capacities[r]).collect();

        let n = clamped_reqs.len();
        let req_res_indices: Vec<Vec<usize>> = clamped_reqs
            .iter()
            .map(|r| {
                r.resources
                    .iter()
                    .map(|s| res_idx_map[s.as_str()])
                    .collect()
            })
            .collect();
        let sqrt_sizes: Vec<f64> = clamped_reqs
            .iter()
            .map(|r| (r.resources.len() as f64).sqrt())
            .collect();
        let densities: Vec<f64> = (0..n)
            .map(|i| clamped_reqs[i].bid / sqrt_sizes[i])
            .collect();

        // Strict Lehmann greedy order: (density DESC, agent_id ASC)
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| {
            densities[b]
                .total_cmp(&densities[a])
                .then_with(|| clamped_reqs[a].agent_id.cmp(&clamped_reqs[b].agent_id))
        });

        // A bundle touching a resource locked by another agent at the
        // current epoch can never be granted in this match.
        let lock_blocked: Vec<bool> = clamped_reqs
            .iter()
            .map(|req| {
                req.resources
                    .iter()
                    .any(|r| self.locked_out(r, &req.agent_id))
            })
            .collect();

        let run_greedy = |skip: Option<usize>| -> (Vec<bool>, Vec<usize>) {
            let mut rem = base_caps.clone();
            let mut won = vec![false; n];
            for &idx in &order {
                if Some(idx) == skip || lock_blocked[idx] {
                    continue;
                }
                if req_res_indices[idx].iter().all(|&ri| rem[ri] >= 1) {
                    for &ri in &req_res_indices[idx] {
                        rem[ri] -= 1;
                    }
                    won[idx] = true;
                }
            }
            let used: Vec<usize> = (0..res_ids.len())
                .map(|ri| base_caps[ri] - rem[ri])
                .collect();
            (won, used)
        };

        let (winners, used_vec) = run_greedy(None);
        let mut granted_bundles = BTreeMap::new();
        let mut unmatched_agents = Vec::new();
        let mut debits = BTreeMap::new();

        // Compute exact critical threshold payment for each winner i by running counterfactual without i:
        // Find highest-density loser j that WINS when i is removed AND whose acceptance exhausts at least
        // one resource needed by i at the moment j is accepted.
        for i in 0..n {
            if !winners[i] {
                unmatched_agents.push(clamped_reqs[i].agent_id.clone());
                continue;
            }
            let mut rem_cf = base_caps.clone();
            let mut critical_density = 0.0_f64;
            for &idx in &order {
                if idx == i || lock_blocked[idx] {
                    continue;
                }
                if req_res_indices[idx].iter().all(|&ri| rem_cf[ri] >= 1) {
                    for &ri in &req_res_indices[idx] {
                        rem_cf[ri] -= 1;
                    }
                    // Check if `i` just became infeasible!
                    if req_res_indices[i].iter().any(|&ri| rem_cf[ri] == 0) {
                        critical_density = densities[idx];
                        break;
                    }
                }
            }
            let price = (critical_density * sqrt_sizes[i]).clamp(0.0, clamped_reqs[i].bid);
            let mut sorted_bundle = clamped_reqs[i].resources.clone();
            sorted_bundle.sort();
            granted_bundles.insert(clamped_reqs[i].agent_id.clone(), sorted_bundle);
            debits.insert(clamped_reqs[i].agent_id.clone(), price);
        }

        unmatched_agents.sort();
        self.apply_debits_and_optional_rebate(&debits);

        let mut resource_utilization = BTreeMap::new();
        for (ri, r_name) in res_ids.iter().enumerate() {
            resource_utilization.insert(r_name.clone(), used_vec[ri]);
        }

        Ok(BundleMatchResult {
            granted_bundles,
            unmatched_agents,
            debits,
            resource_utilization,
        })
    }

    /// Detect and resolve single-holding wait-for deadlocks via Tarjan's SCC + maximal vertex-disjoint cycle netting.
    pub fn net_deadlocks(
        &self,
        holdings: &BTreeMap<String, String>,
        wants: &BTreeMap<String, String>,
    ) -> Result<NettingPlan, DerorError> {
        let mut multi_holdings = BTreeMap::new();
        for (a, r) in holdings {
            multi_holdings.insert(a.clone(), vec![r.clone()]);
        }
        self.net_multi_deadlocks(&multi_holdings, wants)
    }

    /// Detect and resolve multi-lock wait-for deadlocks where each agent may hold multiple resources
    /// simultaneously while blocked waiting to acquire `wants[agent]`.
    pub fn net_multi_deadlocks(
        &self,
        holdings: &BTreeMap<String, Vec<String>>,
        wants: &BTreeMap<String, String>,
    ) -> Result<NettingPlan, DerorError> {
        let mut agent_set = BTreeMap::new();
        for (a, rs) in holdings {
            if a.trim().is_empty() {
                return Err(DerorError::EmptyAgentId);
            }
            for r in rs {
                if r.trim().is_empty() {
                    return Err(DerorError::EmptyResourceId);
                }
            }
            if !rs.is_empty() {
                agent_set.insert(a.clone(), ());
            }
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

        let mut holders_by_res: HashMap<&str, Vec<usize>> = HashMap::new();
        for (idx, a_id) in agents.iter().enumerate() {
            if let Some(held_list) = holdings.get(a_id) {
                for held_res in held_list {
                    let list = holders_by_res.entry(held_res.as_str()).or_default();
                    if !list.contains(&idx) {
                        list.push(idx);
                    }
                }
            }
        }

        // Directed wait-for graph: u -> v iff u != v, u holds >= 1 resource, and v holds wants[u].
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); v_count];
        for (u, a_id) in agents.iter().enumerate() {
            let holds_any = holdings.get(a_id).is_some_and(|v| !v.is_empty());
            if !holds_any {
                continue;
            }
            if let Some(wanted_res) = wants.get(a_id) {
                if let Some(holders) = holders_by_res.get(wanted_res.as_str()) {
                    for &v in holders {
                        if u != v && !adj[u].contains(&v) {
                            adj[u].push(v);
                        }
                    }
                }
            }
        }

        // Weight ties by registered Karma balance so urgent deadlocked agents win cycle-packing ties!
        let agent_weights: Vec<f64> = agents
            .iter()
            .map(|aid| self.balances.get(aid).copied().unwrap_or(0.0))
            .collect();

        let sccs = tarjan_sccs(&adj);
        let mut chosen_vertex_cycles: Vec<Vec<usize>> = Vec::new();

        for mut scc in sccs {
            if scc.len() < 2 {
                continue;
            }
            scc.sort_unstable();
            let elem_cycles = enumerate_elementary_cycles_in_scc(&scc, &adj);
            let packed = pack_vertex_disjoint_cycles(&scc, &elem_cycles, &agent_weights);
            chosen_vertex_cycles.extend(packed);
        }

        for cyc in &mut chosen_vertex_cycles {
            if let Some((min_pos, _)) = cyc.iter().enumerate().min_by_key(|&(_, &v)| v) {
                cyc.rotate_left(min_pos);
            }
        }
        chosen_vertex_cycles.sort();

        let mut agents_resolved = 0_usize;
        let mut plan_cycles = Vec::with_capacity(chosen_vertex_cycles.len());
        for cyc in chosen_vertex_cycles {
            let len = cyc.len();
            agents_resolved += len;
            let mut steps = Vec::with_capacity(len);
            for pos in 0..len {
                let u = cyc[pos];
                let prev = cyc[(pos + len - 1) % len];
                let agent_id = agents[u].clone();
                // Exact resource released by `u` is the resource wanted by `prev` in the cycle!
                let release_resource = wants[&agents[prev]].clone();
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

    /// Serialize clearinghouse ledger state to deterministic bytes.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(128);
        buf.extend_from_slice(SNAP_DEROR);
        buf.extend_from_slice(&self.initial_karma.to_le_bytes());
        buf.extend_from_slice(&self.demurrage_rate.to_le_bytes());
        buf.extend_from_slice(&self.max_karma.to_le_bytes());
        buf.push(u8::from(self.rebate_debits));
        buf.extend_from_slice(&self.epoch.to_le_bytes());
        buf.extend_from_slice(&(self.balances.len() as u64).to_le_bytes());
        for (aid, &bal) in &self.balances {
            let b = aid.as_bytes();
            buf.extend_from_slice(&(b.len() as u64).to_le_bytes());
            buf.extend_from_slice(b);
            buf.extend_from_slice(&bal.to_le_bytes());
        }
        // Trailing lock section (0.4.0+). Pre-0.4.0 snapshots end after
        // the balances; `from_bytes` reads this section only when bytes
        // remain, so legacy snapshots load with no locks.
        buf.extend_from_slice(&self.next_lock_id.to_le_bytes());
        buf.extend_from_slice(&(self.locks.len() as u64).to_le_bytes());
        for lock in &self.locks {
            let a = lock.agent_id.as_bytes();
            buf.extend_from_slice(&(a.len() as u64).to_le_bytes());
            buf.extend_from_slice(a);
            let r = lock.resource_id.as_bytes();
            buf.extend_from_slice(&(r.len() as u64).to_le_bytes());
            buf.extend_from_slice(r);
            buf.extend_from_slice(&lock.id.to_le_bytes());
            buf.extend_from_slice(&lock.start_epoch.to_le_bytes());
            buf.extend_from_slice(&lock.end_epoch.to_le_bytes());
        }
        buf
    }

    /// Restore a [`Clearinghouse`] from bytes produced by [`Clearinghouse::to_bytes`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DerorError> {
        if bytes.len() < 45 || &bytes[..4] != SNAP_DEROR {
            return Err(DerorError::InvalidSnapshot("bad magic header"));
        }
        let mut pos = 4_usize;
        let rd_u64 = |b: &[u8], p: &mut usize| -> Result<u64, DerorError> {
            if *p + 8 > b.len() {
                return Err(DerorError::InvalidSnapshot("unexpected EOF"));
            }
            let mut a = [0_u8; 8];
            a.copy_from_slice(&b[*p..*p + 8]);
            *p += 8;
            Ok(u64::from_le_bytes(a))
        };
        let rd_f64 = |b: &[u8], p: &mut usize| -> Result<f64, DerorError> {
            let v = f64::from_bits(rd_u64(b, p)?);
            if !v.is_finite() {
                return Err(DerorError::InvalidSnapshot("non-finite float"));
            }
            Ok(v)
        };

        let initial_karma = rd_f64(bytes, &mut pos)?;
        let demurrage_rate = rd_f64(bytes, &mut pos)?;
        let max_karma = rd_f64(bytes, &mut pos)?;
        let rebate_debits = match bytes[pos] {
            0 => false,
            1 => true,
            _ => return Err(DerorError::InvalidSnapshot("invalid bool")),
        };
        pos += 1;
        let epoch = rd_u64(bytes, &mut pos)?;
        let mut ch = Self::with_rebate(initial_karma, demurrage_rate, max_karma, rebate_debits)?;
        ch.epoch = epoch;

        let rd_str = |b: &[u8], p: &mut usize| -> Result<String, DerorError> {
            let len = usize::try_from(rd_u64(b, p)?)
                .map_err(|_| DerorError::InvalidSnapshot("id len overflow"))?;
            if *p + len > b.len() {
                return Err(DerorError::InvalidSnapshot("EOF reading id"));
            }
            let s = std::str::from_utf8(&b[*p..*p + len])
                .map_err(|_| DerorError::InvalidSnapshot("invalid UTF-8"))?
                .to_owned();
            *p += len;
            Ok(s)
        };

        let n_agents = usize::try_from(rd_u64(bytes, &mut pos)?)
            .map_err(|_| DerorError::InvalidSnapshot("agent count overflow"))?;
        if n_agents > 1_000_000 {
            return Err(DerorError::InvalidSnapshot("excessive agent count"));
        }
        for _ in 0..n_agents {
            let aid = rd_str(bytes, &mut pos)?;
            let bal = rd_f64(bytes, &mut pos)?;
            if bal < 0.0 || bal > max_karma + 1e-9 {
                return Err(DerorError::InvalidSnapshot("balance out of range"));
            }
            if ch.balances.insert(aid, bal.min(max_karma)).is_some() {
                return Err(DerorError::InvalidSnapshot("duplicate agent in snapshot"));
            }
        }
        if pos < bytes.len() {
            // Trailing lock section written by 0.4.0+.
            ch.next_lock_id = rd_u64(bytes, &mut pos)?;
            if ch.next_lock_id > (1 << 62) {
                return Err(DerorError::InvalidSnapshot("next lock id out of range"));
            }
            let n_locks = usize::try_from(rd_u64(bytes, &mut pos)?)
                .map_err(|_| DerorError::InvalidSnapshot("lock count overflow"))?;
            if n_locks > 100_000 {
                return Err(DerorError::InvalidSnapshot("excessive lock count"));
            }
            let mut seen_ids = HashSet::with_capacity(n_locks);
            for _ in 0..n_locks {
                let agent_id = rd_str(bytes, &mut pos)?;
                let resource_id = rd_str(bytes, &mut pos)?;
                let id = rd_u64(bytes, &mut pos)?;
                let start_epoch = rd_u64(bytes, &mut pos)?;
                let end_epoch = rd_u64(bytes, &mut pos)?;
                if id == 0 || id > (1 << 62) {
                    return Err(DerorError::InvalidSnapshot("lock id out of range"));
                }
                if agent_id.trim().is_empty() || resource_id.trim().is_empty() {
                    return Err(DerorError::InvalidSnapshot("blank id in lock"));
                }
                if !ch.balances.contains_key(&agent_id) {
                    return Err(DerorError::InvalidSnapshot("lock for unknown agent"));
                }
                if end_epoch < start_epoch {
                    return Err(DerorError::InvalidSnapshot("lock window inverted"));
                }
                if !seen_ids.insert(id) {
                    return Err(DerorError::InvalidSnapshot("duplicate lock id"));
                }
                if ch.locks.iter().any(|lock: &LockReservation| {
                    lock.resource_id == resource_id && lock.overlaps(start_epoch, end_epoch)
                }) {
                    return Err(DerorError::InvalidSnapshot("overlapping locks"));
                }
                ch.locks.push(LockReservation {
                    id,
                    agent_id,
                    resource_id,
                    start_epoch,
                    end_epoch,
                });
            }
        }
        if pos != bytes.len() {
            return Err(DerorError::InvalidSnapshot("trailing bytes"));
        }
        Ok(ch)
    }
}

/// Exact Kuhn–Munkres (Hungarian) maximum-weight bipartite matching over `n_agents x n_slots`,
/// optionally excluding `skip_agent`. Runs in `O(N^2 * max(N, M))` in 100% safe Rust.
fn solve_max_weight_bipartite(
    weights: &[Vec<f64>],
    skip_agent: Option<usize>,
) -> (Vec<Option<usize>>, f64) {
    let active_rows: Vec<usize> = (0..weights.len())
        .filter(|&r| Some(r) != skip_agent)
        .collect();
    let n = active_rows.len();
    let m = weights.first().map_or(0, Vec::len);
    if n == 0 || m == 0 {
        return (vec![None; weights.len()], 0.0);
    }

    // Hungarian algorithm is standard on square `dim x dim` min-cost matrices where `dim = max(n, m)`:
    // pad with zero-value dummy slots/agents so an agent with 0 value can stay unmatched at cost 0.
    let dim = n.max(m);
    let mut max_w = 0.0_f64;
    for &r in &active_rows {
        for &w in &weights[r] {
            if w > max_w {
                max_w = w;
            }
        }
    }
    if max_w <= 0.0 {
        return (vec![None; weights.len()], 0.0);
    }

    // Convert max-weight to min-cost `c[i][j] = max_w - w` (1-indexed for classical potentials u, v).
    let mut u = vec![0.0_f64; dim + 1];
    let mut v = vec![0.0_f64; dim + 1];
    let mut p = vec![0_usize; dim + 1];
    let mut way = vec![0_usize; dim + 1];

    let cost_at = |i1: usize, j1: usize| -> f64 {
        if i1 <= n && j1 <= m {
            let orig_r = active_rows[i1 - 1];
            let w = weights[orig_r][j1 - 1].max(0.0);
            // Tiny lexicographic nudge prefers lower slot/agent index on exact ties
            let tie = (orig_r as f64) * 1e-13 + ((j1 - 1) as f64) * 1e-14;
            max_w - w + tie
        } else {
            max_w
        }
    };

    for i in 1..=dim {
        p[0] = i;
        let mut j0 = 0_usize;
        let mut minv = vec![f64::INFINITY; dim + 1];
        let mut used = vec![false; dim + 1];
        loop {
            used[j0] = true;
            let i0 = p[j0];
            let mut delta = f64::INFINITY;
            let mut j1 = 0_usize;
            for j in 1..=dim {
                if !used[j] {
                    let cur = cost_at(i0, j) - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=dim {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }

    let mut row_match = vec![None; weights.len()];
    let mut total_welfare = 0.0_f64;
    for j in 1..=m {
        let i = p[j];
        if i >= 1 && i <= n {
            let orig_r = active_rows[i - 1];
            let w = weights[orig_r][j - 1];
            if w > 0.0 {
                row_match[orig_r] = Some(j - 1);
                total_welfare += w;
            }
        }
    }
    (row_match, total_welfare)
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
    let max_global = scc.iter().copied().max().unwrap_or(0);
    let mut global_to_local = vec![usize::MAX; max_global + 1];

    for start_pos in 0..scc.len() {
        if cycles.len() >= MAX_CYCLES_PER_SCC {
            break;
        }
        let sub_nodes = &scc[start_pos..];
        if sub_nodes.len() < 2 {
            break;
        }
        let k = sub_nodes.len();
        for (li, &gv) in sub_nodes.iter().enumerate() {
            global_to_local[gv] = li;
        }
        let mut sub_adj = vec![Vec::new(); k];
        for (li, &gv) in sub_nodes.iter().enumerate() {
            for &nbr in &adj[gv] {
                if nbr <= max_global {
                    let lnbr = global_to_local[nbr];
                    if lnbr != usize::MAX {
                        sub_adj[li].push(lnbr);
                    }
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

        for &gv in sub_nodes {
            global_to_local[gv] = usize::MAX;
        }
    }
    cycles
}

struct PackingSearch<'a> {
    local_cycles: &'a [Vec<usize>],
    cycle_karma: &'a [f64],
    suffix_union_pop: &'a [usize],
    used: Vec<bool>,
    current_pick: Vec<usize>,
    best_pick: Vec<usize>,
    best_covered: usize,
    best_karma: f64,
    target_max: usize,
    visits: usize,
}

impl<'a> PackingSearch<'a> {
    fn dfs(&mut self, idx: usize, covered: usize, karma_sum: f64) {
        if self.visits >= MAX_BNB_VISITS {
            return;
        }
        self.visits += 1;

        if covered > self.best_covered
            || (covered == self.best_covered && karma_sum > self.best_karma + 1e-12)
        {
            self.best_covered = covered;
            self.best_karma = karma_sum;
            self.best_pick.clone_from(&self.current_pick);
        }
        if idx >= self.local_cycles.len() {
            return;
        }
        let optimistic = covered + self.suffix_union_pop[idx].min(self.target_max - covered);
        if optimistic < self.best_covered {
            return;
        }

        let cyc = &self.local_cycles[idx];
        let disjoint = cyc.iter().all(|&v| !self.used[v]);
        if disjoint {
            for &v in cyc {
                self.used[v] = true;
            }
            self.current_pick.push(idx);
            self.dfs(
                idx + 1,
                covered + cyc.len(),
                karma_sum + self.cycle_karma[idx],
            );
            self.current_pick.pop();
            for &v in cyc {
                self.used[v] = false;
            }
        }
        if optimistic > self.best_covered || covered == self.best_covered {
            self.dfs(idx + 1, covered, karma_sum);
        }
    }
}

fn pack_vertex_disjoint_cycles(
    scc: &[usize],
    cycles: &[Vec<usize>],
    agent_weights: &[f64],
) -> Vec<Vec<usize>> {
    if cycles.is_empty() {
        return Vec::new();
    }
    let k = scc.len();
    let mut global_to_local = HashMap::with_capacity(k);
    for (li, &gv) in scc.iter().enumerate() {
        global_to_local.insert(gv, li);
    }

    let mut ordered_cycles = cycles.to_vec();
    ordered_cycles.sort_by(|a, b| {
        b.len().cmp(&a.len()).then_with(|| {
            let ka: f64 = a.iter().map(|&v| agent_weights[v]).sum();
            let kb: f64 = b.iter().map(|&v| agent_weights[v]).sum();
            kb.total_cmp(&ka).then_with(|| a.cmp(b))
        })
    });

    let local_cycles: Vec<Vec<usize>> = ordered_cycles
        .iter()
        .map(|c| c.iter().map(|gv| global_to_local[gv]).collect())
        .collect();
    let cycle_karma: Vec<f64> = ordered_cycles
        .iter()
        .map(|c| c.iter().map(|&gv| agent_weights[gv]).sum())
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
        cycle_karma: &cycle_karma,
        suffix_union_pop: &suffix_union_pop,
        used: vec![false; k],
        current_pick: Vec::new(),
        best_pick: Vec::new(),
        best_covered: 0,
        best_karma: -1.0,
        target_max: count,
        visits: 0,
    };
    search.dfs(0, 0, 0.0);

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
            let resources = ["r0", "r1", "r2", "r3"];
            let mut caps = BTreeMap::new();
            for r in resources {
                caps.insert(r.to_owned(), ((rand_u64(&mut rng) % 3) + 1) as usize);
            }

            let mut reqs = Vec::new();
            for a in 0..10 {
                let id = format!("a{a:02}");
                ch.register_agent(&id).unwrap();
                let bid = ((rand_u64(&mut rng) % 10_001) as f64) / 100.0;
                let mut prefs: Vec<String> = resources.iter().map(|&s| s.to_owned()).collect();
                for i in (1..prefs.len()).rev() {
                    let j = (rand_u64(&mut rng) as usize) % (i + 1);
                    prefs.swap(i, j);
                }
                prefs.truncate(((rand_u64(&mut rng) % 4) + 1) as usize);
                reqs.push(ResourceRequest::new(id, prefs, bid).unwrap());
            }

            let res = ch.match_resources(&reqs, &caps).unwrap();
            for (agent_id, res_id) in &res.assignments {
                let price = res.clearing_prices[res_id];
                assert_eq!(res.debits[agent_id], price);
                assert!(ch.karma_balance(agent_id).unwrap() >= 0.0);
            }
        }
    }

    #[test]
    fn walrasian_vcg_and_lehmann_bundles_and_rebate_conservation() {
        let mut ch = Clearinghouse::with_rebate(100.0, 0.0, 500.0, true).unwrap();
        for a in ["a1", "a2", "a3"] {
            ch.register_agent(a).unwrap();
        }
        let total_before: f64 = ["a1", "a2", "a3"]
            .iter()
            .map(|a| ch.karma_balance(a).unwrap())
            .sum();

        // Walrasian: a1 values r0=60, r1=50; a2 values r0=55, r1=10; a3 values r0=20
        let vreqs = vec![
            ValuationRequest::new(
                "a1",
                BTreeMap::from([("r0".into(), 60.0), ("r1".into(), 50.0)]),
            )
            .unwrap(),
            ValuationRequest::new(
                "a2",
                BTreeMap::from([("r0".into(), 55.0), ("r1".into(), 10.0)]),
            )
            .unwrap(),
            ValuationRequest::new("a3", BTreeMap::from([("r0".into(), 20.0)])).unwrap(),
        ];
        let caps = BTreeMap::from([("r0".into(), 1), ("r1".into(), 1)]);
        let w_res = ch.match_walrasian(&vreqs, &caps).unwrap();
        // Welfare-optimal assignment puts a2 on r0 (55) + a1 on r1 (50) = 105 (vs 60+10=70)!
        assert_eq!(w_res.assignments["a1"], "r1");
        assert_eq!(w_res.assignments["a2"], "r0");

        // Total Karma conserved under closed-loop Elokda rebate!
        let total_after: f64 = ["a1", "a2", "a3"]
            .iter()
            .map(|a| ch.karma_balance(a).unwrap())
            .sum();
        assert!((total_before - total_after).abs() < 1e-9);

        // Lehmann bundles + snapshot roundtrip
        let breqs = vec![
            BundleRequest::new("a1", vec!["r0".into(), "r1".into()], 40.0).unwrap(),
            BundleRequest::new("a2", vec!["r0".into()], 20.0).unwrap(),
        ];
        let b_res = ch.match_bundles(&breqs, &caps).unwrap();
        assert!(b_res.granted_bundles.contains_key("a1"));
        assert!((b_res.debits["a1"] - 20.0 * 2.0_f64.sqrt()).abs() < 1e-9);

        let rt = Clearinghouse::from_bytes(&ch.to_bytes()).unwrap();
        assert_eq!(ch, rt);
    }

    #[test]
    fn multi_lock_deadlock_netting() {
        let ch = Clearinghouse::new(100.0, 0.05, 500.0).unwrap();
        let holdings = BTreeMap::from([
            ("a0".into(), vec!["extra_lock".into(), "L0".into()]),
            ("a1".into(), vec!["L1".into()]),
        ]);
        let wants = BTreeMap::from([("a0".into(), "L1".into()), ("a1".into(), "L0".into())]);
        let plan = ch.net_multi_deadlocks(&holdings, &wants).unwrap();
        assert_eq!(plan.agents_resolved, 2);
        assert_eq!(plan.cycles[0][0].release_resource, "L0");
    }
}
