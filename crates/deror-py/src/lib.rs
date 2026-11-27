use std::collections::BTreeMap;
use std::str::FromStr;

use deror::{
    Clearinghouse as CoreClearinghouse, DerorError, JubileeMode,
    JubileeReport as CoreJubileeReport, MatchResult as CoreMatchResult,
    NettingPlan as CoreNettingPlan, ResourceRequest as CoreResourceRequest,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

fn to_py_err(err: DerorError) -> PyErr {
    PyValueError::new_err(err.to_string())
}

#[pyclass(name = "ResourceRequest", module = "deror", frozen)]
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

fn extract_request(obj: &Bound<'_, PyAny>) -> PyResult<CoreResourceRequest> {
    if let Ok(req) = obj.extract::<PyResourceRequest>() {
        return Ok(req.inner);
    }
    if let Ok(dict) = obj.downcast::<PyDict>() {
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

#[pyclass(name = "MatchResult", module = "deror", frozen)]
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

#[pyclass(name = "NettingPlan", module = "deror", frozen)]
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

#[pyclass(name = "JubileeReport", module = "deror", frozen)]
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

#[pyclass(name = "Clearinghouse", module = "deror")]
pub struct PyClearinghouse {
    inner: CoreClearinghouse,
}

#[pymethods]
impl PyClearinghouse {
    #[new]
    #[pyo3(signature = (initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0))]
    fn new(initial_karma: f64, demurrage_rate: f64, max_karma: f64) -> PyResult<Self> {
        let inner =
            CoreClearinghouse::new(initial_karma, demurrage_rate, max_karma).map_err(to_py_err)?;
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
        requests: Vec<Bound<'_, PyAny>>,
        capacities: BTreeMap<String, isize>,
    ) -> PyResult<PyMatchResult> {
        let mut core_reqs = Vec::with_capacity(requests.len());
        for item in &requests {
            core_reqs.push(extract_request(item)?);
        }
        let mut core_caps = BTreeMap::new();
        for (res, cap) in capacities {
            let Ok(ucap) = usize::try_from(cap) else {
                return Err(PyValueError::new_err(format!(
                    "negative capacity {cap} for resource '{res}'"
                )));
            };
            core_caps.insert(res, ucap);
        }
        let inner = self
            .inner
            .match_resources(&core_reqs, &core_caps)
            .map_err(to_py_err)?;
        Ok(PyMatchResult { inner })
    }

    fn net_deadlocks(
        &self,
        holdings: BTreeMap<String, String>,
        wants: BTreeMap<String, String>,
    ) -> PyResult<PyNettingPlan> {
        let inner = self
            .inner
            .net_deadlocks(&holdings, &wants)
            .map_err(to_py_err)?;
        Ok(PyNettingPlan { inner })
    }

    fn advance_epoch(&mut self) -> u64 {
        self.inner.advance_epoch()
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
}

#[pymodule]
fn _deror(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyResourceRequest>()?;
    m.add_class::<PyMatchResult>()?;
    m.add_class::<PyNettingPlan>()?;
    m.add_class::<PyJubileeReport>()?;
    m.add_class::<PyClearinghouse>()?;
    Ok(())
}
