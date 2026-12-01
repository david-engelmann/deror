"""Reproducible 20-agent swarm contention & deadlock benchmark for `deror`.

Simulates 20 agents contending for 4 exclusive locks (`lock_0`..`lock_3`) and
2 reviewer slots (`rev_0`, `rev_1`) over 200 epochs:
  - 10 long-running background agents (`bg_00`..`bg_09`, 3-epoch slot hold time),
  - 6 persistent high-priority/noisy agents (`noisy_00`..`noisy_05`, 2-epoch hold,
    flagging static priority continuously),
  - 4 genuinely bursty urgent incident-response agents (`urg_00`..`urg_03`, 1-epoch
    hold, bursting on ~12% of epochs),
  - Periodic circular lock-upgrade waits that stall deadlocked locks for 4 epochs
    unless resolved atomically via cycle netting.

Compares `deror` vs. FIFO vs. Static Priority flags on:
  - p99 urgent wait time (epochs),
  - deadlocks resolved, and
  - background starvation rate (% of background tasks waiting > 10 epochs).
"""

from __future__ import annotations

from dataclasses import dataclass
import time
from deror import Clearinghouse, ResourceRequest


def splitmix64(x: int) -> int:
    x = (x + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
    x = ((x ^ (x >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
    return (x ^ (x >> 31)) & 0xFFFFFFFFFFFFFFFF


def uniform(seed: int) -> float:
    return (splitmix64(seed) >> 11) / float(1 << 53)


@dataclass(frozen=True)
class TaskSpec:
    agent_id: str
    role: str  # "bg" | "noisy" | "urgent"
    static_high_prio: bool
    duration: int
    prefs: list[str]


def build_epoch_stream(
    n_epochs: int = 200,
) -> tuple[list[list[TaskSpec]], list[tuple[dict[str, str], dict[str, str]]]]:
    locks = ["lock_0", "lock_1", "lock_2", "lock_3"]
    revs = ["rev_0", "rev_1"]
    stream: list[list[TaskSpec]] = []
    deadlocks: list[tuple[dict[str, str], dict[str, str]]] = []

    for ep in range(n_epochs):
        arrivals: list[TaskSpec] = []

        # 10 long-running background agents (3-epoch jobs, 70% submission chance when free)
        for i in range(10):
            s = ep * 1_000 + i
            if uniform(s) < 0.70:
                l1 = locks[splitmix64(s + 11) % 4]
                l2 = locks[(splitmix64(s + 22) % 3 + 1 + splitmix64(s + 11) % 4) % 4]
                r1 = revs[splitmix64(s + 33) % 2]
                prefs = list(dict.fromkeys([l1, l2, r1]))
                arrivals.append(TaskSpec(f"bg_{i:02d}", "bg", False, 3, prefs))

        # 6 noisy agents abusing static priority flags (2-epoch jobs, 80% submission chance)
        for i in range(6):
            s = ep * 1_000 + 200 + i
            if uniform(s) < 0.80:
                r1 = revs[splitmix64(s + 11) % 2]
                l1 = locks[splitmix64(s + 22) % 4]
                l2 = locks[(splitmix64(s + 33) + 1) % 4]
                prefs = list(dict.fromkeys([r1, l1, l2]))
                arrivals.append(TaskSpec(f"noisy_{i:02d}", "noisy", True, 2, prefs))

        # 4 genuinely bursty urgent incident agents (1-epoch jobs, 12% burst rate)
        for i in range(4):
            s = ep * 1_000 + 400 + i
            if uniform(s) < 0.12:
                r1 = revs[splitmix64(s + 11) % 2]
                r2 = revs[(splitmix64(s + 11) + 1) % 2]
                l1 = locks[splitmix64(s + 22) % 4]
                prefs = list(dict.fromkeys([r1, r2, l1]))
                arrivals.append(TaskSpec(f"urg_{i:02d}", "urgent", True, 1, prefs))

        stream.append(arrivals)

        # Every 5 epochs, lock-upgrade requests form a 3-way or pair of 2-way wait-for cycles
        if ep % 5 == 3:
            if ep % 10 == 3:
                h = {"bg_00": "lock_0", "bg_01": "lock_1", "noisy_00": "lock_2"}
                w = {"bg_00": "lock_1", "bg_01": "lock_2", "noisy_00": "lock_0"}
            else:
                h = {
                    "bg_02": "lock_0",
                    "noisy_01": "lock_1",
                    "bg_03": "lock_2",
                    "urg_00": "lock_3",
                }
                w = {
                    "bg_02": "lock_1",
                    "noisy_01": "lock_0",
                    "bg_03": "lock_3",
                    "urg_00": "lock_2",
                }
            deadlocks.append((h, w))
        else:
            deadlocks.append(({}, {}))

    return stream, deadlocks


def percentile_99(values: list[int]) -> float:
    if not values:
        return 0.0
    s = sorted(values)
    idx = min(len(s) - 1, max(0, int(0.99 * (len(s) - 1) + 0.999999)))
    return float(s[idx])


def simulate_deror(
    stream: list[list[TaskSpec]],
    deadlocks: list[tuple[dict[str, str], dict[str, str]]],
) -> tuple[float, int, float, float]:
    resources = ["lock_0", "lock_1", "lock_2", "lock_3", "rev_0", "rev_1"]
    all_agents = (
        [f"bg_{i:02d}" for i in range(10)]
        + [f"noisy_{i:02d}" for i in range(6)]
        + [f"urg_{i:02d}" for i in range(4)]
    )
    lib_s = 0.0
    t_lib = time.perf_counter()
    ch = Clearinghouse(initial_karma=120.0, demurrage_rate=0.02, max_karma=500.0)
    for aid in all_agents:
        ch.register_agent(aid)
    lib_s += time.perf_counter() - t_lib

    slot_free_at = {r: 0 for r in resources}
    agent_busy_until = {a: 0 for a in all_agents}
    waiting: dict[str, tuple[int, TaskSpec]] = {}

    urgent_waits: list[int] = []
    bg_waits: list[int] = []
    deadlocks_netted = 0

    for ep, specs in enumerate(stream):
        # Resolve circular lock-upgrade deadlocks atomically via cycle netting (zero lock stall!)
        h, w = deadlocks[ep]
        if h:
            t_lib = time.perf_counter()
            plan = ch.net_deadlocks(h, w)
            lib_s += time.perf_counter() - t_lib
            deadlocks_netted += plan.cycle_count

        for sp in specs:
            if sp.agent_id not in waiting and agent_busy_until[sp.agent_id] <= ep:
                waiting[sp.agent_id] = (ep, sp)

        # Cooperative idle / quick-finishing agents earn modest yield credit
        for aid in all_agents:
            if aid not in waiting and agent_busy_until[aid] <= ep:
                t_lib = time.perf_counter()
                ch.credit_yield(aid, 5.0)
                lib_s += time.perf_counter() - t_lib

        caps = {r: (1 if slot_free_at[r] <= ep else 0) for r in resources}
        reqs: list[ResourceRequest] = []
        for aid, (arr_ep, sp) in waiting.items():
            t_lib = time.perf_counter()
            bal = ch.karma_balance(aid)
            lib_s += time.perf_counter() - t_lib
            wait_age = ep - arr_ep
            if sp.role == "urgent":
                # True bursty urgent responders conserved Karma while idle -> strong decisive bid
                bid = bal * 0.75
            elif sp.role == "noisy":
                # Persistent priority-spammers bid aggressively every time and rapidly deplete Karma!
                bid = bal * 0.70
            else:
                # Background jobs bid modestly and escalate smoothly with wait age to prevent starvation
                bid = bal * min(0.90, 0.20 + 0.08 * wait_age)
            t_lib = time.perf_counter()
            req = ResourceRequest(aid, sp.prefs, bid)
            lib_s += time.perf_counter() - t_lib
            reqs.append(req)

        if reqs and any(v > 0 for v in caps.values()):
            t_lib = time.perf_counter()
            res = ch.match_resources(reqs, caps)
            assignments = res.assignments
            lib_s += time.perf_counter() - t_lib
            for aid, r_assigned in assignments.items():
                arr_ep, sp = waiting.pop(aid)
                wait = ep - arr_ep
                slot_free_at[r_assigned] = ep + sp.duration
                agent_busy_until[aid] = ep + sp.duration
                if sp.role == "urgent":
                    urgent_waits.append(wait)
                elif sp.role == "bg":
                    bg_waits.append(wait)

        t_lib = time.perf_counter()
        ch.advance_epoch()
        if (ep + 1) % 50 == 0:
            ch.proclaim_jubilee(mode="progressive_haircut", cap=180.0, haircut_rate=0.4)
        lib_s += time.perf_counter() - t_lib

    for arr_ep, sp in waiting.values():
        wait = len(stream) - arr_ep
        if sp.role == "urgent":
            urgent_waits.append(wait)
        elif sp.role == "bg":
            bg_waits.append(wait)

    starved = sum(1 for w in bg_waits if w > 10)
    return percentile_99(urgent_waits), deadlocks_netted, 100.0 * starved / max(1, len(bg_waits)), lib_s


def simulate_baseline(
    stream: list[list[TaskSpec]],
    deadlocks: list[tuple[dict[str, str], dict[str, str]]],
    static_priority: bool,
) -> tuple[float, int, float]:
    resources = ["lock_0", "lock_1", "lock_2", "lock_3", "rev_0", "rev_1"]
    all_agents = (
        [f"bg_{i:02d}" for i in range(10)]
        + [f"noisy_{i:02d}" for i in range(6)]
        + [f"urg_{i:02d}" for i in range(4)]
    )
    slot_free_at = {r: 0 for r in resources}
    agent_busy_until = {a: 0 for a in all_agents}
    waiting: dict[str, tuple[int, TaskSpec]] = {}

    urgent_waits: list[int] = []
    bg_waits: list[int] = []

    for ep, specs in enumerate(stream):
        # Without cycle netting, deadlocked locks freeze until a 3-epoch timeout expires!
        h, _w = deadlocks[ep]
        if h:
            for locked_res in h.values():
                slot_free_at[locked_res] = max(slot_free_at[locked_res], ep + 3)

        for sp in specs:
            if sp.agent_id not in waiting and agent_busy_until[sp.agent_id] <= ep:
                waiting[sp.agent_id] = (ep, sp)

        if static_priority:
            ordered = sorted(
                waiting.values(),
                key=lambda item: (0 if item[1].static_high_prio else 1, item[0], item[1].agent_id),
            )
        else:
            ordered = sorted(waiting.values(), key=lambda item: (item[0], item[1].agent_id))

        for arr_ep, sp in ordered:
            for pref in sp.prefs:
                if slot_free_at[pref] <= ep:
                    slot_free_at[pref] = ep + sp.duration
                    agent_busy_until[sp.agent_id] = ep + sp.duration
                    waiting.pop(sp.agent_id)
                    wait = ep - arr_ep
                    if sp.role == "urgent":
                        urgent_waits.append(wait)
                    elif sp.role == "bg":
                        bg_waits.append(wait)
                    break

    for arr_ep, sp in waiting.values():
        wait = len(stream) - arr_ep
        if sp.role == "urgent":
            urgent_waits.append(wait)
        elif sp.role == "bg":
            bg_waits.append(wait)

    starved = sum(1 for w in bg_waits if w > 10)
    return percentile_99(urgent_waits), 0, 100.0 * starved / max(1, len(bg_waits))


def run_reservation_leg() -> None:
    """Advance lock reservations (0.4.0): zero double-booking, live.

    A planner books `lock_0` for epochs 5..=7 ahead of time. Three
    overlapping rival bookings are refused as conflicts; an adjacent
    booking (8..=9) succeeds. Matches then run for epochs 0..9 with the
    planner bidding 10 against rivals at 90/80: inside the planner's
    window the planner holds `lock_0` despite the lowest bid, inside
    8..=9 the adjacent holder does, and no epoch ever assigns `lock_0`
    to two agents.
    """
    ch = Clearinghouse(initial_karma=10000.0, demurrage_rate=0.0, max_karma=10000.0)
    for agent in ("planner", "rival_a", "rival_b"):
        ch.register_agent(agent)
    ch.reserve_lock("planner", "lock_0", 5, 7)
    conflicts = 0
    for agent, start, end in (("rival_a", 4, 6), ("rival_b", 7, 9), ("rival_a", 0, 5)):
        try:
            ch.reserve_lock(agent, "lock_0", start, end)
        except ValueError as exc:
            if "lock conflict" not in str(exc):
                raise
            conflicts += 1
    ch.reserve_lock("rival_b", "lock_0", 8, 9)

    caps = {"lock_0": 1, "lock_1": 1}
    double_booked = 0
    planner_epochs = 0
    adjacent_epochs = 0
    for ep in range(10):
        reqs = [
            ResourceRequest("planner", ["lock_0", "lock_1"], 10.0),
            ResourceRequest("rival_a", ["lock_0", "lock_1"], 90.0),
            ResourceRequest("rival_b", ["lock_0", "lock_1"], 80.0),
        ]
        res = ch.match_resources(reqs, caps)
        holders = [a for a, r in res.assignments.items() if r == "lock_0"]
        if len(holders) > 1:
            double_booked += 1
        if 5 <= ep <= 7 and holders == ["planner"]:
            planner_epochs += 1
        if ep in (8, 9) and holders == ["rival_b"]:
            adjacent_epochs += 1
        ch.advance_epoch()
    print()
    print("Advance-lock reservation leg (0.4.0)")
    print(
        f"Conflicting bookings refused: {conflicts} of 3; "
        f"double-booked epochs: {double_booked} of 10"
    )
    print(
        f"Planner held lock_0 through its window: {planner_epochs} of 3 epochs "
        f"(bid 10 vs 90/80); adjacent holder: {adjacent_epochs} of 2 epochs"
    )


def main() -> None:
    t_wall0 = time.perf_counter()
    stream, deadlocks = build_epoch_stream(200)

    deror_p99, deror_dl, deror_starve, lib_s = simulate_deror(stream, deadlocks)
    fifo_p99, fifo_dl, fifo_starve = simulate_baseline(stream, deadlocks, static_priority=False)
    prio_p99, prio_dl, prio_starve = simulate_baseline(stream, deadlocks, static_priority=True)
    elapsed_ms = lib_s * 1000.0
    wall_ms = (time.perf_counter() - t_wall0) * 1000.0

    print("deror 20-Agent Swarm Contention Benchmark (200 epochs, 4 locks + 2 reviewer slots)")
    print(f"Runtime: {elapsed_ms:.2f} ms")
    print(f"Wall time: {wall_ms:.2f} ms (incl. baselines & data generation)")
    print("-" * 78)
    print(
        f"{'Allocator':<24} {'p99 Urgent Wait':>17} {'Deadlocks Netted':>18} {'Starvation Rate':>16}"
    )
    print("-" * 78)
    print(
        f"{'deror (Karma + GS)':<24} "
        f"{deror_p99:>14.1f} ep "
        f"{deror_dl:>18d} "
        f"{deror_starve:>15.2f}%"
    )
    print(
        f"{'FIFO Queue':<24} "
        f"{fifo_p99:>14.1f} ep "
        f"{fifo_dl:>18d} "
        f"{fifo_starve:>15.2f}%"
    )
    print(
        f"{'Static Priority Flag':<24} "
        f"{prio_p99:>14.1f} ep "
        f"{prio_dl:>18d} "
        f"{prio_starve:>15.2f}%"
    )
    print("-" * 78)
    run_reservation_leg()


if __name__ == "__main__":
    main()
