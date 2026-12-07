#![warn(missing_docs)]
//! Python bindings for the `deror` non-monetary Karma clearinghouse, bundle matcher, and cycle netter.

use std::collections::BTreeMap;
use std::str::FromStr;

use deror::{
    BundleMatchResult as CoreBundleMatchResult, BundleRequest as CoreBundleRequest,
    Clearinghouse as CoreClearinghouse, DerorError, JubileeMode,
    JubileeReport as CoreJubileeReport, LockReservation as CoreLockReservation,
    MatchResult as CoreMatchResult, NettingPlan as CoreNettingPlan,
    ResourceRequest as CoreResourceRequest, ValuationRequest as CoreValuationRequest,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

fn to_py_err(err: DerorError) -> PyErr {
    PyValueError::new_err(err.to_string())
}

/// Ordered preference list and Karma bid for single-slot deferred-acceptance matching.
#[pyclass(name = "ResourceRequest", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyResourceRequest {
    pub(crate) inner: CoreResourceRequest,
}

#[pymethods]
impl PyResourceRequest {
    #[new]
    fn new(agent_id: String, preferences: Vec<String>, bid: f64) -> PyResult<Self> {
        let inner = CoreResourceRequest::new(agent_id, preferences, bid).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn agent_id(&self) -> &str {
        &self.inner.agent_id
    }

    #[getter]
    fn preferences(&self) -> Vec<String> {
        self.inner.preferences.clone()
    }

    #[getter]
    fn bid(&self) -> f64 {
        self.inner.bid
    }

    fn __repr__(&self) -> String {
        format!(
            "ResourceRequest(agent_id={:?}, preferences={:?}, bid={:.4})",
            self.inner.agent_id, self.inner.preferences, self.inner.bid
        )
    }
}

/// All-or-nothing multi-resource bundle bid for `Clearinghouse.match_bundles`.
#[pyclass(name = "BundleRequest", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyBundleRequest {
    pub(crate) inner: CoreBundleRequest,
}

#[pymethods]
impl PyBundleRequest {
    #[new]
    fn new(agent_id: String, resources: Vec<String>, bid: f64) -> PyResult<Self> {
        let inner = CoreBundleRequest::new(agent_id, resources, bid).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn agent_id(&self) -> &str {
        &self.inner.agent_id
    }

    #[getter]
    fn resources(&self) -> Vec<String> {
        self.inner.resources.clone()
    }

    #[getter]
    fn bid(&self) -> f64 {
        self.inner.bid
    }

    fn __repr__(&self) -> String {
        format!(
            "BundleRequest(agent_id={:?}, resources={:?}, bid={:.4})",
            self.inner.agent_id, self.inner.resources, self.inner.bid
        )
    }
}

/// Per-resource Karma valuations for `Clearinghouse.match_walrasian`.
#[pyclass(name = "ValuationRequest", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyValuationRequest {
    pub(crate) inner: CoreValuationRequest,
}

#[pymethods]
impl PyValuationRequest {
    #[new]
    fn new(agent_id: String, valuations: BTreeMap<String, f64>) -> PyResult<Self> {
        let inner = CoreValuationRequest::new(agent_id, valuations).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn agent_id(&self) -> &str {
        &self.inner.agent_id
    }

    #[getter]
    fn valuations(&self) -> BTreeMap<String, f64> {
        self.inner.valuations.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "ValuationRequest(agent_id={:?}, valuations={:?})",
            self.inner.agent_id, self.inner.valuations
        )
    }
}

fn extract_request(obj: &Bound<'_, PyAny>) -> PyResult<CoreResourceRequest> {
    if let Ok(req) = obj.extract::<PyResourceRequest>() {
        return Ok(req.inner);
    }
    if let Ok(dict) = obj.cast::<PyDict>() {
        let agent_id: String = dict
            .get_item("agent_id")?
            .ok_or_else(|| PyValueError::new_err("request dict missing 'agent_id'"))?
            .extract()?;
        let preferences: Vec<String> = dict
            .get_item("preferences")?
            .ok_or_else(|| PyValueError::new_err("request dict missing 'preferences'"))?
            .extract()?;
        let bid: f64 = dict
            .get_item("bid")?
            .ok_or_else(|| PyValueError::new_err("request dict missing 'bid'"))?
            .extract()?;
        return CoreResourceRequest::new(agent_id, preferences, bid).map_err(to_py_err);
    }
    Err(PyValueError::new_err(
        "each request must be a ResourceRequest or dict with keys ('agent_id', 'preferences', 'bid')",
    ))
}

fn extract_caps(capacities: BTreeMap<String, isize>) -> PyResult<BTreeMap<String, usize>> {
    let mut core_caps = BTreeMap::new();
    for (res, cap) in capacities {
        let Ok(ucap) = usize::try_from(cap) else {
            return Err(PyValueError::new_err(format!(
                "negative capacity {cap} for resource '{res}'"
            )));
        };
        core_caps.insert(res, ucap);
    }
    Ok(core_caps)
}

/// Assignments, clearing prices, debits, and post-match balances for single-slot matching.
#[pyclass(name = "MatchResult", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyMatchResult {
    inner: CoreMatchResult,
}

#[pymethods]
impl PyMatchResult {
    #[getter]
    fn assignments(&self) -> BTreeMap<String, String> {
        self.inner.assignments.clone()
    }

    #[getter]
    fn unmatched_agents(&self) -> Vec<String> {
        self.inner.unmatched_agents.clone()
    }

    #[getter]
    fn clearing_prices(&self) -> BTreeMap<String, f64> {
        self.inner.clearing_prices.clone()
    }

    #[getter]
    fn debits(&self) -> BTreeMap<String, f64> {
        self.inner.debits.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "MatchResult(matched={}, unmatched={}, clearing_prices={:?})",
            self.inner.assignments.len(),
            self.inner.unmatched_agents.len(),
            self.inner.clearing_prices
        )
    }
}

/// Winning bundles, resource shadow prices, debits, and balances for bundle matching.
#[pyclass(name = "BundleMatchResult", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyBundleMatchResult {
    inner: CoreBundleMatchResult,
}

#[pymethods]
impl PyBundleMatchResult {
    #[getter]
    fn granted_bundles(&self) -> BTreeMap<String, Vec<String>> {
        self.inner.granted_bundles.clone()
    }

    #[getter]
    fn unmatched_agents(&self) -> Vec<String> {
        self.inner.unmatched_agents.clone()
    }

    #[getter]
    fn debits(&self) -> BTreeMap<String, f64> {
        self.inner.debits.clone()
    }

    #[getter]
    fn resource_utilization(&self) -> BTreeMap<String, usize> {
        self.inner.resource_utilization.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "BundleMatchResult(granted={}, unmatched={})",
            self.inner.granted_bundles.len(),
            self.inner.unmatched_agents.len()
        )
    }
}

/// Disjoint wait-for cycles resolved without Karma movement by `net_deadlocks` or `net_multi_deadlocks`.
#[pyclass(name = "NettingPlan", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyNettingPlan {
    inner: CoreNettingPlan,
}

#[pymethods]
impl PyNettingPlan {
    #[getter]
    fn cycles(&self) -> Vec<Vec<(String, String, String)>> {
        self.inner
            .cycles
            .iter()
            .map(|cyc| {
                cyc.iter()
                    .map(|s| {
                        (
                            s.agent_id.clone(),
                            s.release_resource.clone(),
                            s.acquire_resource.clone(),
                        )
                    })
                    .collect()
            })
            .collect()
    }

    #[getter]
    fn agents_resolved(&self) -> usize {
        self.inner.agents_resolved
    }

    #[getter]
    fn cycle_count(&self) -> usize {
        self.inner.cycles.len()
    }

    fn __repr__(&self) -> String {
        format!(
            "NettingPlan(cycle_count={}, agents_resolved={})",
            self.inner.cycles.len(),
            self.inner.agents_resolved
        )
    }
}

/// Karma erased and post-jubilee balances returned by `Clearinghouse.proclaim_jubilee`.
#[pyclass(name = "JubileeReport", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyJubileeReport {
    inner: CoreJubileeReport,
}

#[pymethods]
impl PyJubileeReport {
    #[getter]
    fn mode(&self) -> &'static str {
        self.inner.mode.as_str()
    }

    #[getter]
    fn agents_affected(&self) -> usize {
        self.inner.agents_affected
    }

    #[getter]
    fn total_karma_before(&self) -> f64 {
        self.inner.total_karma_before
    }

    #[getter]
    fn total_karma_after(&self) -> f64 {
        self.inner.total_karma_after
    }

    #[getter]
    fn karma_erased(&self) -> f64 {
        self.inner.karma_erased
    }

    fn __repr__(&self) -> String {
        format!(
            "JubileeReport(mode={:?}, agents_affected={}, karma_erased={:.2})",
            self.inner.mode.as_str(),
            self.inner.agents_affected,
            self.inner.karma_erased
        )
    }
}

/// Advance epoch-window reservation created by `Clearinghouse.reserve_lock`.
#[pyclass(name = "LockReservation", module = "deror", frozen, from_py_object)]
#[derive(Debug, Clone)]
pub struct PyLockReservation {
    inner: CoreLockReservation,
}

#[pymethods]
impl PyLockReservation {
    #[getter]
    fn id(&self) -> u64 {
        self.inner.id
    }

    #[getter]
    fn agent_id(&self) -> &str {
        &self.inner.agent_id
    }

    #[getter]
    fn resource_id(&self) -> &str {
        &self.inner.resource_id
    }

    #[getter]
    fn start_epoch(&self) -> u64 {
        self.inner.start_epoch
    }

    #[getter]
    fn end_epoch(&self) -> u64 {
        self.inner.end_epoch
    }

    fn covers(&self, epoch: u64) -> bool {
        self.inner.covers(epoch)
    }

    fn __repr__(&self) -> String {
        format!(
            "LockReservation(id={}, agent_id='{}', resource_id='{}', start_epoch={}, end_epoch={})",
            self.inner.id,
            self.inner.agent_id,
            self.inner.resource_id,
            self.inner.start_epoch,
            self.inner.end_epoch
        )
    }
}

/// Stateful non-monetary Karma ledger, matcher, advance-lock scheduler, and deadlock netter.
#[pyclass(name = "Clearinghouse", module = "deror")]
pub struct PyClearinghouse {
    inner: CoreClearinghouse,
}

#[pymethods]
impl PyClearinghouse {
    #[new]
    #[pyo3(signature = (initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0, rebate_debits=false))]
    fn new(
        initial_karma: f64,
        demurrage_rate: f64,
        max_karma: f64,
        rebate_debits: bool,
    ) -> PyResult<Self> {
        let inner =
            CoreClearinghouse::with_rebate(initial_karma, demurrage_rate, max_karma, rebate_debits)
                .map_err(to_py_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn initial_karma(&self) -> f64 {
        self.inner.initial_karma()
    }

    #[getter]
    fn demurrage_rate(&self) -> f64 {
        self.inner.demurrage_rate()
    }

    #[getter]
    fn max_karma(&self) -> f64 {
        self.inner.max_karma()
    }

    #[getter]
    fn rebate_debits(&self) -> bool {
        self.inner.rebate_debits()
    }

    #[getter]
    fn epoch(&self) -> u64 {
        self.inner.epoch()
    }

    fn register_agent(&mut self, agent_id: String) -> PyResult<()> {
        self.inner.register_agent(agent_id).map_err(to_py_err)
    }

    fn karma_balance(&self, agent_id: &str) -> PyResult<f64> {
        self.inner.karma_balance(agent_id).map_err(to_py_err)
    }

    fn credit_yield(&mut self, agent_id: &str, amount: f64) -> PyResult<f64> {
        self.inner.credit_yield(agent_id, amount).map_err(to_py_err)
    }

    fn match_resources(
        &mut self,
        py: Python<'_>,
        requests: Vec<Bound<'_, PyAny>>,
        capacities: BTreeMap<String, isize>,
    ) -> PyResult<PyMatchResult> {
        let mut core_reqs = Vec::with_capacity(requests.len());
        for item in &requests {
            core_reqs.push(extract_request(item)?);
        }
        let core_caps = extract_caps(capacities)?;
        let inner_ref = &mut self.inner;
        let inner = py
            .detach(|| inner_ref.match_resources(&core_reqs, &core_caps))
            .map_err(to_py_err)?;
        Ok(PyMatchResult { inner })
    }

    fn match_walrasian(
        &mut self,
        py: Python<'_>,
        requests: Vec<PyValuationRequest>,
        capacities: BTreeMap<String, isize>,
    ) -> PyResult<PyMatchResult> {
        let core_reqs: Vec<CoreValuationRequest> = requests.into_iter().map(|r| r.inner).collect();
        let core_caps = extract_caps(capacities)?;
        let inner_ref = &mut self.inner;
        let inner = py
            .detach(|| inner_ref.match_walrasian(&core_reqs, &core_caps))
            .map_err(to_py_err)?;
        Ok(PyMatchResult { inner })
    }

    fn match_bundles(
        &mut self,
        py: Python<'_>,
        requests: Vec<PyBundleRequest>,
        capacities: BTreeMap<String, isize>,
    ) -> PyResult<PyBundleMatchResult> {
        let core_reqs: Vec<CoreBundleRequest> = requests.into_iter().map(|r| r.inner).collect();
        let core_caps = extract_caps(capacities)?;
        let inner_ref = &mut self.inner;
        let inner = py
            .detach(|| inner_ref.match_bundles(&core_reqs, &core_caps))
            .map_err(to_py_err)?;
        Ok(PyBundleMatchResult { inner })
    }

    fn net_deadlocks(
        &self,
        py: Python<'_>,
        holdings: BTreeMap<String, String>,
        wants: BTreeMap<String, String>,
    ) -> PyResult<PyNettingPlan> {
        let inner_ref = &self.inner;
        let inner = py
            .detach(|| inner_ref.net_deadlocks(&holdings, &wants))
            .map_err(to_py_err)?;
        Ok(PyNettingPlan { inner })
    }

    fn net_multi_deadlocks(
        &self,
        py: Python<'_>,
        holdings: BTreeMap<String, Vec<String>>,
        wants: BTreeMap<String, String>,
    ) -> PyResult<PyNettingPlan> {
        let inner_ref = &self.inner;
        let inner = py
            .detach(|| inner_ref.net_multi_deadlocks(&holdings, &wants))
            .map_err(to_py_err)?;
        Ok(PyNettingPlan { inner })
    }

    fn advance_epoch(&mut self) -> u64 {
        self.inner.advance_epoch()
    }

    fn reserve_lock(
        &mut self,
        agent_id: String,
        resource_id: String,
        start_epoch: u64,
        end_epoch: u64,
    ) -> PyResult<PyLockReservation> {
        let inner = self
            .inner
            .reserve_lock(agent_id, resource_id, start_epoch, end_epoch)
            .map_err(to_py_err)?;
        Ok(PyLockReservation { inner })
    }

    fn cancel_lock(&mut self, lock_id: u64) -> PyResult<PyLockReservation> {
        let inner = self.inner.cancel_lock(lock_id).map_err(to_py_err)?;
        Ok(PyLockReservation { inner })
    }

    fn locks(&self) -> Vec<PyLockReservation> {
        self.inner
            .locks()
            .iter()
            .cloned()
            .map(|inner| PyLockReservation { inner })
            .collect()
    }

    fn lock_at(&self, resource_id: &str, epoch: u64) -> Option<PyLockReservation> {
        self.inner
            .lock_at(resource_id, epoch)
            .cloned()
            .map(|inner| PyLockReservation { inner })
    }

    fn active_locks(&self, epoch: u64) -> Vec<PyLockReservation> {
        self.inner
            .active_locks(epoch)
            .into_iter()
            .cloned()
            .map(|inner| PyLockReservation { inner })
            .collect()
    }

    fn locks_for_agent(&self, agent_id: &str) -> Vec<PyLockReservation> {
        self.inner
            .locks_for_agent(agent_id)
            .into_iter()
            .cloned()
            .map(|inner| PyLockReservation { inner })
            .collect()
    }

    #[pyo3(signature = (mode="reset_to_baseline", cap=None, haircut_rate=0.5))]
    fn proclaim_jubilee(
        &mut self,
        mode: &str,
        cap: Option<f64>,
        haircut_rate: f64,
    ) -> PyResult<PyJubileeReport> {
        let parsed_mode = JubileeMode::from_str(mode).map_err(to_py_err)?;
        let inner = self
            .inner
            .proclaim_jubilee(parsed_mode, cap, haircut_rate)
            .map_err(to_py_err)?;
        Ok(PyJubileeReport { inner })
    }

    fn to_bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.inner.to_bytes())
    }

    #[staticmethod]
    fn from_bytes(data: &[u8]) -> PyResult<Self> {
        let inner = CoreClearinghouse::from_bytes(data).map_err(to_py_err)?;
        Ok(Self { inner })
    }

    fn __reduce__<'py>(&self, py: Python<'py>) -> PyResult<(Py<PyAny>, (Bound<'py, PyBytes>,))> {
        let cls = py.get_type::<Self>();
        let from_bytes = cls.getattr("from_bytes")?.unbind();
        Ok((from_bytes, (self.to_bytes(py),)))
    }

    fn __repr__(&self) -> String {
        format!(
            "Clearinghouse(epoch={}, initial_karma={}, demurrage_rate={})",
            self.inner.epoch(),
            self.inner.initial_karma(),
            self.inner.demurrage_rate(),
        )
    }
}

#[pymodule]
fn _deror(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyResourceRequest>()?;
    m.add_class::<PyBundleRequest>()?;
    m.add_class::<PyValuationRequest>()?;
    m.add_class::<PyMatchResult>()?;
    m.add_class::<PyBundleMatchResult>()?;
    m.add_class::<PyNettingPlan>()?;
    m.add_class::<PyJubileeReport>()?;
    m.add_class::<PyLockReservation>()?;
    m.add_class::<PyClearinghouse>()?;
    Ok(())
}
