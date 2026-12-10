from __future__ import annotations

import math
import pickle
import pytest

import deror
from deror import BundleRequest, Clearinghouse, ResourceRequest, ValuationRequest


def splitmix64(x: int) -> int:
    x = (x + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
    return (x ^ (x >> 31)) & 0xFFFFFFFFFFFFFFFF


def test_gale_shapley_stability_and_threshold_debits_randomized() -> None:
    seed = 12345
    resources = ["lock_a", "lock_b", "rev_0", "rev_1"]

    for _trial in range(100):
        ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0)
        capacities: dict[str, int] = {}
        for r in resources:
            seed += 1
            capacities[r] = (splitmix64(seed) % 3) + 1

        requests: list[ResourceRequest] = []
        initial_balances: dict[str, float] = {}
        for i in range(12):
            aid = f"agent_{i:02d}"
            ch.register_agent(aid)
            seed += 1
            extra = float(splitmix64(seed) % 80)
            bal = ch.credit_yield(aid, extra)
            initial_balances[aid] = bal

            prefs = list(resources)
            for k in range(len(prefs) - 1, 0, -1):
                seed += 1
                j = splitmix64(seed) % (k + 1)
                prefs[k], prefs[j] = prefs[j], prefs[k]
            seed += 1
            prefs = prefs[: (splitmix64(seed) % 4) + 1]

            seed += 1
            bid = round((splitmix64(seed) / float(1 << 64)) * bal, 4)
            requests.append(ResourceRequest(aid, prefs, bid))

        res = ch.match_resources(requests, capacities)
        req_map = {r.agent_id: r for r in requests}

        holders_by_res: dict[str, list[ResourceRequest]] = {r: [] for r in resources}
        for aid, r_assigned in res.assignments.items():
            req = req_map[aid]
            price = res.clearing_prices[r_assigned]
            assert price <= req.bid + 1e-12
            assert math.isclose(res.debits[aid], price, rel_tol=0.0, abs_tol=1e-12)
            new_bal = ch.karma_balance(aid)
            assert new_bal >= 0.0
            assert math.isclose(new_bal, initial_balances[aid] - price, rel_tol=0.0, abs_tol=1e-9)
            holders_by_res[r_assigned].append(req)

        for r, cap in capacities.items():
            assert len(holders_by_res[r]) <= cap

        for req in requests:
            assigned = res.assignments.get(req.agent_id)
            cutoff_idx = (
                req.preferences.index(assigned) if assigned is not None else len(req.preferences)
            )
            for preferred_res in req.preferences[:cutoff_idx]:
                holders = holders_by_res[preferred_res]
                assert len(holders) == capacities[preferred_res]
                for h in holders:
                    assert (h.bid > req.bid) or (h.bid == req.bid and h.agent_id < req.agent_id)


def test_walrasian_vcg_lehmann_bundles_multi_lock_and_rebates() -> None:
    ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.0, max_karma=500.0, rebate_debits=True)
    for aid in ["a1", "a2", "a3"]:
        ch.register_agent(aid)

    v_reqs = [
        ValuationRequest("a1", {"r0": 60.0, "r1": 50.0}),
        ValuationRequest("a2", {"r0": 55.0, "r1": 10.0}),
        ValuationRequest("a3", {"r0": 20.0}),
    ]
    w_res = ch.match_walrasian(v_reqs, {"r0": 1, "r1": 1})
    assert w_res.assignments == {"a1": "r1", "a2": "r0"}
    # Under rebate_debits=True, total Karma across all 3 agents stays at 300.0!
    tot = sum(ch.karma_balance(aid) for aid in ["a1", "a2", "a3"])
    assert math.isclose(tot, 300.0, abs_tol=1e-9)

    b_reqs = [
        BundleRequest("a1", ["r0", "r1"], bid=45.0),
        BundleRequest("a2", ["r0"], bid=20.0),
    ]
    b_res = ch.match_bundles(b_reqs, {"r0": 1, "r1": 1})
    assert b_res.granted_bundles == {"a1": ["r0", "r1"]}
    assert math.isclose(b_res.debits["a1"], 20.0 * math.sqrt(2.0), abs_tol=1e-9)

    # Multi-lock wait-for deadlock netting
    m_plan = ch.net_multi_deadlocks(
        {"a1": ["extra", "lock_0"], "a2": ["lock_1"]},
        {"a1": "lock_1", "a2": "lock_0"},
    )
    assert m_plan.agents_resolved == 2
    assert m_plan.cycles[0][0] == ("a1", "lock_0", "lock_1")

    restored = pickle.loads(pickle.dumps(ch))
    assert math.isclose(restored.karma_balance("a3"), ch.karma_balance("a3"), abs_tol=1e-12)
    with pytest.raises(ValueError):
        Clearinghouse.from_bytes(b"invalid")


def test_cycle_netting_closed_disjoint_and_atomic_satisfaction() -> None:
    ch = Clearinghouse()
    holdings = {
        "a0": "lock_0",
        "a1": "lock_1",
        "a2": "lock_2",
        "b0": "lock_3",
        "b1": "lock_4",
        "chain_tail": "lock_5",
    }
    wants = {
        "a0": "lock_1",
        "a1": "lock_2",
        "a2": "lock_0",
        "b0": "lock_4",
        "b1": "lock_3",
        "chain_tail": "lock_0",
    }

    plan = ch.net_deadlocks(holdings, wants)
    assert plan.cycle_count == 2
    assert plan.agents_resolved == 5

    visited_agents: set[str] = set()
    sim_holdings = dict(holdings)

    for cyc in plan.cycles:
        assert len(cyc) >= 2
        for idx, (aid, rel_res, acq_res) in enumerate(cyc):
            assert aid not in visited_agents
            visited_agents.add(aid)
            assert rel_res == holdings[aid]
            assert acq_res == wants[aid]
            next_aid, next_rel, _ = cyc[(idx + 1) % len(cyc)]
            assert acq_res == next_rel
            assert holdings[next_aid] == acq_res
        for aid, _rel, acq in cyc:
            sim_holdings[aid] = acq

    for aid in visited_agents:
        assert sim_holdings[aid] == wants[aid]


def test_demurrage_and_jubilee_bound_karma_over_1000_epochs() -> None:
    ch = Clearinghouse(initial_karma=100.0, demurrage_rate=0.05, max_karma=500.0)
    for i in range(5):
        ch.register_agent(f"a{i}")

    assert not hasattr(ch, "transfer")
    assert not hasattr(ch, "transfer_karma")

    for ep in range(1, 1_001):
        ch.credit_yield("a0", 50.0)
        ch.credit_yield("a1", 15.0)
        ch.advance_epoch()
        if ep == 500:
            rep = ch.proclaim_jubilee(mode="progressive_haircut", cap=120.0, haircut_rate=0.6)
            assert rep.karma_erased > 0.0
            assert ch.karma_balance("a0") <= 500.0
        if ep == 900:
            rep_reset = ch.proclaim_jubilee(mode="reset_to_baseline")
            assert math.isclose(rep_reset.total_karma_after, 500.0, rel_tol=0.0, abs_tol=1e-9)

        for i in range(5):
            bal = ch.karma_balance(f"a{i}")
            assert 0.0 <= bal <= 500.0

    assert ch.epoch == 1_000


def test_validation_errors_mapped_to_value_error() -> None:
    with pytest.raises(ValueError):
        Clearinghouse(initial_karma=-1.0)
    with pytest.raises(ValueError):
        Clearinghouse(demurrage_rate=1.0)
    with pytest.raises(ValueError):
        Clearinghouse(initial_karma=200.0, max_karma=100.0)

    ch = Clearinghouse(initial_karma=50.0)
    ch.register_agent("a1")
    with pytest.raises(ValueError):
        ch.register_agent("a1")
    with pytest.raises(ValueError):
        ch.karma_balance("missing")
    with pytest.raises(ValueError):
        ch.credit_yield("a1", -5.0)
    with pytest.raises(ValueError):
        ch.credit_yield("a1", float("nan"))

    with pytest.raises(ValueError):
        ch.match_resources([ResourceRequest("a1", ["r1"], 60.0)], {"r1": 1})
    with pytest.raises(ValueError):
        ch.match_resources([ResourceRequest("a1", ["unknown_res"], 10.0)], {"r1": 1})
    with pytest.raises(ValueError):
        BundleRequest("a1", [], 10.0)
    with pytest.raises(ValueError):
        ch.proclaim_jubilee(mode="progressive_haircut", cap=None)
    with pytest.raises(ValueError):
        ch.proclaim_jubilee(mode="invalid_mode")  # type: ignore[arg-type]


def test_dict_request_parity_zero_capacity_and_maximal_cycle_packing() -> None:
    ch1 = Clearinghouse(initial_karma=100.0)
    ch2 = Clearinghouse(initial_karma=100.0)
    for aid in ["a1", "a2"]:
        ch1.register_agent(aid)
        ch2.register_agent(aid)

    r_obj = ch1.match_resources(
        [ResourceRequest("a1", ["r_zero", "r_ok"], 40.0), ResourceRequest("a2", ["r_ok"], 25.0)],
        {"r_zero": 0, "r_ok": 1},
    )
    r_dict = ch2.match_resources(
        [
            {"agent_id": "a1", "preferences": ["r_zero", "r_ok"], "bid": 40.0},
            {"agent_id": "a2", "preferences": ["r_ok"], "bid": 25.0},
        ],
        {"r_zero": 0, "r_ok": 1},
    )
    assert r_obj.assignments == r_dict.assignments == {"a1": "r_ok"}
    assert r_obj.clearing_prices["r_zero"] == 40.0
    assert r_obj.clearing_prices["r_ok"] == 25.0
    assert ch1.net_deadlocks({}, {}).agents_resolved == 0


def test_public_exports() -> None:
    assert set(deror.__all__) == {
        "BundleMatchResult",
        "BundleRequest",
        "Clearinghouse",
        "JubileeReport",
        "LockReservation",
        "MatchResult",
        "NettingPlan",
        "ResourceRequest",
        "ValuationRequest",
    }


def test_stability_spot_instance() -> None:
    ch = deror.Clearinghouse(100.0, 0.0, 1000.0)
    for a in ("a0", "a1"):
        ch.register_agent(a)
    caps = {"r0": 1}
    reqs = [
        deror.ResourceRequest("a0", ["r0"], 30.0),
        deror.ResourceRequest("a1", ["r0"], 50.0),
    ]
    res = ch.match_resources(reqs, caps)
    # Higher bid wins; price is the rejected bid (second-price form).
    assert res.assignments == {"a1": "r0"}
    assert res.clearing_prices["r0"] == 30.0
    assert ch.karma_balance("a1") == 70.0
    assert ch.karma_balance("a0") == 100.0


def test_karma_demurrage_and_jubilee_python() -> None:
    ch = deror.Clearinghouse(100.0, 0.1, 1000.0)
    ch.register_agent("a")
    ch.advance_epoch()
    assert math.isclose(ch.karma_balance("a"), 90.0)
    ch.credit_yield("a", 60.0)
    rep = ch.proclaim_jubilee("reset_to_baseline")
    assert math.isclose(ch.karma_balance("a"), 100.0)
    assert math.isclose(rep.karma_erased, rep.total_karma_before - rep.total_karma_after)


def test_walrasian_vcg_spot() -> None:
    ch = deror.Clearinghouse(10_000.0, 0.0, 100_000.0)
    for a in ("a0", "a1"):
        ch.register_agent(a)
    reqs = [
        deror.ValuationRequest("a0", {"r0": 10.0, "r1": 0.0}),
        deror.ValuationRequest("a1", {"r0": 8.0, "r1": 6.0}),
    ]
    res = ch.match_walrasian(reqs, {"r0": 1, "r1": 1})
    assert res.assignments == {"a0": "r0", "a1": "r1"}
    # VCG: a0's externality = best without a0 (a1 takes r0 for 8) - (16 - 10) = 2.
    assert math.isclose(res.debits["a0"], 2.0)
    # a1's externality = best without a1 (10) - (16 - 6) = 0.
    assert math.isclose(res.debits["a1"], 0.0)


def test_netting_cycle_python() -> None:
    ch = deror.Clearinghouse(100.0, 0.0, 1000.0)
    plan = ch.net_deadlocks(
        {"a": "ra", "b": "rb"}, {"a": "rb", "b": "ra"}
    )
    assert plan.agents_resolved == 2
    assert len(plan.cycles) == 1 and len(plan.cycles[0]) == 2


def test_lock_reservation_conflict_and_cancel() -> None:
    ch = Clearinghouse(initial_karma=200.0, demurrage_rate=0.0, max_karma=1000.0)
    ch.register_agent("ada")
    ch.register_agent("bob")
    lock = ch.reserve_lock("ada", "gpu", 2, 4)
    assert lock.agent_id == "ada" and lock.resource_id == "gpu"
    assert lock.covers(2) and lock.covers(4) and not lock.covers(5)
    with pytest.raises(ValueError, match="lock conflict"):
        ch.reserve_lock("bob", "gpu", 4, 6)
    # Adjacent window and other resources are fine.
    ch.reserve_lock("bob", "gpu", 5, 6)
    ch.reserve_lock("bob", "cpu", 2, 4)
    assert len(ch.locks_for_agent("bob")) == 2
    at3 = ch.lock_at("gpu", 3)
    assert at3 is not None and at3.agent_id == "ada"
    assert ch.lock_at("gpu", 9) is None
    removed = ch.cancel_lock(lock.id)
    assert removed.id == lock.id
    with pytest.raises(ValueError, match="unknown lock"):
        ch.cancel_lock(lock.id)
    # The freed window can be rebooked.
    ch.reserve_lock("bob", "gpu", 3, 4)


def test_lock_window_validation() -> None:
    ch = Clearinghouse(initial_karma=200.0, demurrage_rate=0.0, max_karma=1000.0)
    ch.register_agent("ada")
    with pytest.raises(ValueError, match="invalid lock window"):
        ch.reserve_lock("ada", "gpu", 5, 3)
    with pytest.raises(ValueError, match="unknown agent"):
        ch.reserve_lock("mallory", "gpu", 1, 2)
    ch.advance_epoch()
    ch.advance_epoch()
    with pytest.raises(ValueError, match="invalid lock window"):
        ch.reserve_lock("ada", "gpu", 1, 9)


def test_locks_enforced_in_matches_and_expire() -> None:
    ch = Clearinghouse(initial_karma=200.0, demurrage_rate=0.0, max_karma=1000.0)
    ch.register_agent("a_rival")
    ch.register_agent("b_holder")
    ch.reserve_lock("b_holder", "gpu", 1, 2)
    ch.advance_epoch()
    caps = {"gpu": 1, "cpu": 1}
    reqs = [
        ResourceRequest("a_rival", ["gpu", "cpu"], 80.0),
        ResourceRequest("b_holder", ["gpu"], 50.0),
    ]
    res = ch.match_resources(reqs, caps)
    assert res.assignments["b_holder"] == "gpu"
    assert res.assignments["a_rival"] == "cpu"
    assert res.clearing_prices["gpu"] == 0.0  # locked-out bid sets no price
    # Walrasian: the rival's 90 valuation cannot take the locked gpu.
    vals = [
        ValuationRequest("a_rival", {"gpu": 90.0, "cpu": 10.0}),
        ValuationRequest("b_holder", {"gpu": 20.0, "cpu": 5.0}),
    ]
    res2 = ch.match_walrasian(vals, caps)
    assert res2.assignments["b_holder"] == "gpu"
    assert res2.assignments["a_rival"] == "cpu"
    # Bundles: a rival bundle touching the locked gpu is not granted.
    bundles = [
        BundleRequest("a_rival", ["gpu", "cpu"], 90.0),
        BundleRequest("b_holder", ["gpu"], 20.0),
    ]
    res3 = ch.match_bundles(bundles, caps)
    assert res3.granted_bundles["b_holder"] == ["gpu"]
    assert "a_rival" in res3.unmatched_agents
    # Expiry: after the window the lock is pruned and the rival wins.
    ch.advance_epoch()
    ch.advance_epoch()
    assert ch.locks() == []
    res4 = ch.match_resources(reqs, caps)
    assert res4.assignments["a_rival"] == "gpu"


def test_locks_snapshot_roundtrip() -> None:
    ch = Clearinghouse(initial_karma=200.0, demurrage_rate=0.0, max_karma=1000.0)
    ch.register_agent("ada")
    first = ch.reserve_lock("ada", "gpu", 2, 4)
    restored = Clearinghouse.from_bytes(ch.to_bytes())
    assert [lock.id for lock in restored.locks()] == [first.id]
    via_pickle = pickle.loads(pickle.dumps(ch))
    restored_lock = via_pickle.lock_at("gpu", 3)
    assert restored_lock is not None and restored_lock.id == first.id

def test_version_and_repr() -> None:
    import deror
    assert deror.__version__ == "0.4.3"
    assert "Clearinghouse(" in repr(deror.Clearinghouse())
