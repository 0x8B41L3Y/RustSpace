//! Pure Rust fleet reserve pools, Sector Sweep order & reinforcement evaluation,
//! and persistent garrison/transit squad composition helpers.

use serde::{Deserialize, Serialize};

use crate::save::SavedFleetUnit;
use crate::sector::SectorId;

use super::{ALL_FLEET_UNIT_KINDS, FleetUnitKind, fleet_unit_stats};

/// Off-map docked reserve storage and kind-indexed ship count bag (zero CPU/render cost).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmpireReservePool {
    #[serde(default)]
    pub vanguards: u32,
    #[serde(default)]
    pub aegis_drones: u32,
    #[serde(default)]
    pub frigates: u32,
}

impl EmpireReservePool {
    /// Constructs a pool from explicit `(vanguards, aegis_drones, frigates)` counts.
    #[must_use]
    pub const fn from_counts(vanguards: u32, aegis_drones: u32, frigates: u32) -> Self {
        Self {
            vanguards,
            aegis_drones,
            frigates,
        }
    }

    /// Constructs a pool containing `count` ships of a single [`FleetUnitKind`].
    #[must_use]
    pub const fn single(kind: FleetUnitKind, count: u32) -> Self {
        match kind {
            FleetUnitKind::VanguardInterceptor => Self::from_counts(count, 0, 0),
            FleetUnitKind::AegisSupportDrone => Self::from_counts(0, count, 0),
            FleetUnitKind::SiegeFrigate => Self::from_counts(0, 0, count),
        }
    }

    /// Tallies an iterator of [`FleetUnitKind`]s into a kind-indexed pool.
    #[must_use]
    pub fn from_kinds(kinds: impl IntoIterator<Item = FleetUnitKind>) -> Self {
        let mut pool = Self::default();
        for kind in kinds {
            pool.add(kind, 1);
        }
        pool
    }

    /// Converts this pool into `(vanguards, aegis_drones, frigates)`.
    #[must_use]
    pub const fn to_tuple(&self) -> (u32, u32, u32) {
        (self.vanguards, self.aegis_drones, self.frigates)
    }

    /// Returns the docked ship count for `kind`.
    #[must_use]
    pub const fn count_of(&self, kind: FleetUnitKind) -> u32 {
        match kind {
            FleetUnitKind::VanguardInterceptor => self.vanguards,
            FleetUnitKind::AegisSupportDrone => self.aegis_drones,
            FleetUnitKind::SiegeFrigate => self.frigates,
        }
    }

    /// Returns a mutable reference to the ship count for `kind`.
    pub fn count_of_mut(&mut self, kind: FleetUnitKind) -> &mut u32 {
        match kind {
            FleetUnitKind::VanguardInterceptor => &mut self.vanguards,
            FleetUnitKind::AegisSupportDrone => &mut self.aegis_drones,
            FleetUnitKind::SiegeFrigate => &mut self.frigates,
        }
    }

    /// Alias for [`Self::count_of`] kept for existing callers.
    #[must_use]
    pub const fn count(&self, kind: FleetUnitKind) -> u32 {
        self.count_of(kind)
    }

    /// Returns all `(kind, count)` pairs in canonical [`ALL_FLEET_UNIT_KINDS`] order.
    #[must_use]
    pub const fn iter_counts(&self) -> [(FleetUnitKind, u32); FleetUnitKind::COUNT] {
        [
            (ALL_FLEET_UNIT_KINDS[0], self.vanguards),
            (ALL_FLEET_UNIT_KINDS[1], self.aegis_drones),
            (ALL_FLEET_UNIT_KINDS[2], self.frigates),
        ]
    }

    /// Total number of ships across all classes (saturating).
    #[must_use]
    pub const fn total_units(&self) -> usize {
        (self.vanguards as usize)
            .saturating_add(self.aegis_drones as usize)
            .saturating_add(self.frigates as usize)
    }

    /// Alias for [`Self::total_units`] kept for existing callers.
    #[must_use]
    pub const fn total(&self) -> usize {
        self.total_units()
    }

    /// Total Global Empire Supply consumed by all ships in this pool (saturating).
    #[must_use]
    pub const fn total_supply(&self) -> usize {
        let mut sum = 0usize;
        let mut i = 0;
        while i < FleetUnitKind::COUNT {
            let kind = ALL_FLEET_UNIT_KINDS[i];
            let count = self.count_of(kind) as usize;
            let cost = fleet_unit_stats(kind).supply_cost as usize;
            sum = sum.saturating_add(count.saturating_mul(cost));
            i += 1;
        }
        sum
    }

    /// Total Flagship Command Capacity cost across all ships in this pool (saturating).
    #[must_use]
    pub const fn total_command_cost(&self) -> u32 {
        let mut sum = 0u32;
        let mut i = 0;
        while i < FleetUnitKind::COUNT {
            let kind = ALL_FLEET_UNIT_KINDS[i];
            let count = self.count_of(kind);
            let cost = fleet_unit_stats(kind).command_cost;
            sum = sum.saturating_add(count.saturating_mul(cost));
            i += 1;
        }
        sum
    }

    /// Returns `true` when zero ships are docked in reserves.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.total_units() == 0
    }

    /// Adds `amount` ships of `kind` into docked reserves (saturating).
    pub fn add(&mut self, kind: FleetUnitKind, amount: u32) {
        let slot = self.count_of_mut(kind);
        *slot = slot.saturating_add(amount);
    }

    /// Withdraws up to `requested` ships of `kind` and returns the actual count taken.
    pub fn take(&mut self, kind: FleetUnitKind, requested: u32) -> u32 {
        let slot = self.count_of_mut(kind);
        let taken = (*slot).min(requested);
        *slot -= taken;
        taken
    }

    /// Withdraws up to `requested` ships across classes in canonical order while clamping the
    /// combined total to `max_total`, returning the actual counts taken as a pool.
    pub fn take_pool(&mut self, requested: Self, max_total: usize) -> Self {
        let mut remaining = max_total;
        let mut taken = Self::default();
        for (kind, req) in requested.iter_counts() {
            let cap = req.min(remaining.min(u32::MAX as usize) as u32);
            let pulled = self.take(kind, cap);
            taken.add(kind, pulled);
            remaining = remaining.saturating_sub(pulled as usize);
        }
        taken
    }

    /// Withdraws up to `(v, a, f)` ships across classes while clamping the combined total
    /// to `max_total`, returning the actual `(vanguards, aegis_drones, frigates)` taken.
    pub fn take_mixed(&mut self, v: u32, a: u32, f: u32, max_total: usize) -> (u32, u32, u32) {
        self.take_pool(Self::from_counts(v, a, f), max_total)
            .to_tuple()
    }

    /// Clamps every class count in this pool to `max_per_class`.
    pub fn clamp_each(&mut self, max_per_class: u32) {
        for kind in ALL_FLEET_UNIT_KINDS {
            let slot = self.count_of_mut(kind);
            *slot = (*slot).min(max_per_class);
        }
    }

    /// Formats a compact class breakdown string (e.g. `"5V / 2A / 1F"`).
    #[must_use]
    pub fn format_breakdown(&self) -> String {
        let [a, b, c] = self.iter_counts();
        format!(
            "{}{} / {}{} / {}{}",
            a.1,
            fleet_unit_stats(a.0).short_code,
            b.1,
            fleet_unit_stats(b.0).short_code,
            c.1,
            fleet_unit_stats(c.0).short_code,
        )
    }
}

fn default_half() -> f32 {
    0.5
}

/// Persistent configuration for an autonomous Sector Sweep operation in an open sector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SectorSweepOrder {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub target_vanguards: u32,
    #[serde(default)]
    pub target_aegis: u32,
    #[serde(default)]
    pub target_frigates: u32,
    #[serde(default)]
    pub auto_reinforce: bool,
    #[serde(default = "default_half")]
    pub reinforce_threshold_ratio: f32,
}

impl Default for SectorSweepOrder {
    fn default() -> Self {
        Self {
            enabled: false,
            target_vanguards: 0,
            target_aegis: 0,
            target_frigates: 0,
            auto_reinforce: false,
            reinforce_threshold_ratio: 0.5,
        }
    }
}

impl SectorSweepOrder {
    /// Returns the target ship count for `kind`.
    #[must_use]
    pub const fn target_count_of(&self, kind: FleetUnitKind) -> u32 {
        match kind {
            FleetUnitKind::VanguardInterceptor => self.target_vanguards,
            FleetUnitKind::AegisSupportDrone => self.target_aegis,
            FleetUnitKind::SiegeFrigate => self.target_frigates,
        }
    }

    /// Returns a mutable reference to the target ship count for `kind`.
    pub fn target_count_of_mut(&mut self, kind: FleetUnitKind) -> &mut u32 {
        match kind {
            FleetUnitKind::VanguardInterceptor => &mut self.target_vanguards,
            FleetUnitKind::AegisSupportDrone => &mut self.target_aegis,
            FleetUnitKind::SiegeFrigate => &mut self.target_frigates,
        }
    }

    /// Returns the target composition as a kind-indexed [`EmpireReservePool`].
    #[must_use]
    pub const fn target_pool(&self) -> EmpireReservePool {
        EmpireReservePool::from_counts(
            self.target_vanguards,
            self.target_aegis,
            self.target_frigates,
        )
    }

    /// Overwrites all target ship counts from `pool`.
    pub fn set_targets_from_pool(&mut self, pool: EmpireReservePool) {
        self.target_vanguards = pool.vanguards;
        self.target_aegis = pool.aegis_drones;
        self.target_frigates = pool.frigates;
    }

    /// Clears all target ship counts back to zero.
    pub fn clear_targets(&mut self) {
        self.set_targets_from_pool(EmpireReservePool::default());
    }

    /// Clamps every target count to `max_per_class`.
    pub fn clamp_targets(&mut self, max_per_class: u32) {
        for kind in ALL_FLEET_UNIT_KINDS {
            let slot = self.target_count_of_mut(kind);
            *slot = (*slot).min(max_per_class);
        }
    }

    /// Returns all `(kind, target_count)` pairs in canonical order.
    #[must_use]
    pub const fn iter_target_counts(&self) -> [(FleetUnitKind, u32); FleetUnitKind::COUNT] {
        self.target_pool().iter_counts()
    }

    /// Total target ship strength for this sweep task force.
    #[must_use]
    pub const fn target_total(&self) -> u32 {
        self.target_vanguards
            .saturating_add(self.target_aegis)
            .saturating_add(self.target_frigates)
    }

    /// Returns `true` when the order is completely inactive with zero target counts.
    #[must_use]
    pub fn is_default_inactive(&self) -> bool {
        !self.enabled && self.target_pool().is_empty() && !self.auto_reinforce
    }
}

/// Pure evaluation outcome for an autonomous Sector Sweep auto-reinforcement check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReinforcementDecision {
    NotNeeded,
    Deploy {
        vanguards: u32,
        aegis_drones: u32,
        frigates: u32,
    },
    ReserveDepleted,
}

/// Evaluates whether an active [`SectorSweepOrder`] has dropped to or below its reinforcement
/// threshold (`reinforce_threshold_ratio`, default `0.5`) and computes the exact replacement mix
/// available from `reserve` within `available_sector_slots`.
#[must_use]
pub fn evaluate_sweep_reinforcement(
    order: &SectorSweepOrder,
    live_v: u32,
    live_a: u32,
    live_f: u32,
    reserve: &EmpireReservePool,
    available_sector_slots: usize,
) -> ReinforcementDecision {
    let target_total = order.target_total();
    if !order.enabled || !order.auto_reinforce || target_total == 0 {
        return ReinforcementDecision::NotNeeded;
    }

    let live = EmpireReservePool::from_counts(live_v, live_a, live_f);
    let live_total = live
        .vanguards
        .saturating_add(live.aegis_drones)
        .saturating_add(live.frigates);
    let ratio = if order.reinforce_threshold_ratio.is_finite() {
        order.reinforce_threshold_ratio.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let threshold = (target_total as f32) * ratio;
    if (live_total as f32) > threshold {
        return ReinforcementDecision::NotNeeded;
    }

    let mut deficits = EmpireReservePool::default();
    for (kind, target) in order.iter_target_counts() {
        *deficits.count_of_mut(kind) = target.saturating_sub(live.count_of(kind));
    }
    if deficits.is_empty() || available_sector_slots == 0 {
        return ReinforcementDecision::NotNeeded;
    }

    let mut preview = *reserve;
    let deploy = preview.take_pool(deficits, available_sector_slots);
    if deploy.is_empty() {
        ReinforcementDecision::ReserveDepleted
    } else {
        ReinforcementDecision::Deploy {
            vanguards: deploy.vanguards,
            aegis_drones: deploy.aegis_drones,
            frigates: deploy.frigates,
        }
    }
}

/// Drafts a balanced `(vanguards, aegis_drones, frigates)` task-force composition from `reserve`
/// up to `desired_total` ships (~55% Vanguards, ~20% Aegis Drones, ~25% Siege Frigates, backfilling
/// from remaining classes if any class is short).
#[must_use]
pub fn draft_sweep_composition_from_reserve(
    reserve: &EmpireReservePool,
    desired_total: u32,
) -> (u32, u32, u32) {
    if desired_total == 0 || reserve.is_empty() {
        return (0, 0, 0);
    }

    let want_v = ((desired_total as f32) * 0.55).round() as u32;
    let want_a = ((desired_total as f32) * 0.20).round() as u32;
    let want_f = desired_total.saturating_sub(want_v.saturating_add(want_a));
    let desired = EmpireReservePool::from_counts(want_v, want_a, want_f);

    let mut draft = EmpireReservePool::default();
    for (kind, want) in desired.iter_counts() {
        *draft.count_of_mut(kind) = want.min(reserve.count_of(kind));
    }

    let mut remaining = desired_total.saturating_sub(draft.total_units() as u32);
    for kind in [
        FleetUnitKind::VanguardInterceptor,
        FleetUnitKind::SiegeFrigate,
        FleetUnitKind::AegisSupportDrone,
    ] {
        if remaining == 0 {
            break;
        }
        let avail = reserve.count_of(kind).saturating_sub(draft.count_of(kind));
        let extra = remaining.min(avail);
        draft.add(kind, extra);
        remaining -= extra;
    }

    draft.to_tuple()
}

/// Persistent snapshot of a single garrisoned fleet unit stationed in an open sector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedGarrisonUnit {
    pub kind: FleetUnitKind,
    pub hp: f32,
    pub shield: f32,
    pub hub_id: u64,
}

/// In-flight troop squad redeploying between sectors or hubs with a deterministic transit timer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitSquad {
    pub id: u64,
    pub from_sector: SectorId,
    pub to_sector: SectorId,
    pub target_hub_id: Option<u64>,
    pub units: Vec<SavedFleetUnit>,
    pub remaining_secs: f32,
    pub total_secs: f32,
}

impl TransitSquad {
    /// Returns the kind-indexed ship counts carried by this transit squad.
    #[must_use]
    pub fn count_by_kind(&self) -> EmpireReservePool {
        EmpireReservePool::from_kinds(self.units.iter().map(|u| u.kind))
    }

    /// Returns the number of ships of `kind` in this transit squad.
    #[must_use]
    pub fn count_of(&self, kind: FleetUnitKind) -> u32 {
        self.count_by_kind().count_of(kind)
    }

    /// Returns all `(kind, count)` pairs in canonical order for this transit squad.
    #[must_use]
    pub fn iter_counts(&self) -> [(FleetUnitKind, u32); FleetUnitKind::COUNT] {
        self.count_by_kind().iter_counts()
    }

    /// Total number of ships in this transit squad.
    #[must_use]
    pub fn total_units(&self) -> usize {
        self.units.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empire_reserve_pool_add_take_saturation_and_supply_parity() {
        let mut pool = EmpireReservePool::default();
        assert!(pool.is_empty());
        assert_eq!(pool.total_units(), 0);
        assert_eq!(pool.total_supply(), 0);
        assert_eq!(pool.total_command_cost(), 0);

        pool.add(FleetUnitKind::VanguardInterceptor, 10);
        pool.add(FleetUnitKind::AegisSupportDrone, 4);
        pool.add(FleetUnitKind::SiegeFrigate, 3);
        assert!(!pool.is_empty());
        assert_eq!(pool.total(), 17);
        assert_eq!(pool.total_units(), 17);
        assert_eq!(pool.total_supply(), 17);
        assert_eq!(pool.total_command_cost(), 10 + 4 * 2 + 3 * 3);
        assert_eq!(pool.count_of(FleetUnitKind::VanguardInterceptor), 10);
        assert_eq!(pool.count_of(FleetUnitKind::AegisSupportDrone), 4);
        assert_eq!(pool.count_of(FleetUnitKind::SiegeFrigate), 3);
        assert_eq!(pool.format_breakdown(), "10V / 4A / 3F");
        assert_eq!(
            pool.iter_counts(),
            [
                (FleetUnitKind::VanguardInterceptor, 10),
                (FleetUnitKind::AegisSupportDrone, 4),
                (FleetUnitKind::SiegeFrigate, 3),
            ]
        );

        // Single-class take clamps to available without underflow
        assert_eq!(pool.take(FleetUnitKind::SiegeFrigate, 5), 3);
        assert_eq!(pool.count_of(FleetUnitKind::SiegeFrigate), 0);
        assert_eq!(pool.take(FleetUnitKind::SiegeFrigate, 1), 0);

        // Saturating add does not overflow u32
        let mut sat = EmpireReservePool::single(FleetUnitKind::VanguardInterceptor, u32::MAX - 2);
        sat.add(FleetUnitKind::VanguardInterceptor, 10);
        assert_eq!(sat.count_of(FleetUnitKind::VanguardInterceptor), u32::MAX);

        // Re-seed frigates and test take_mixed clamping against max_total
        pool.add(FleetUnitKind::SiegeFrigate, 5);
        let (v, a, f) = pool.take_mixed(8, 4, 5, 10);
        assert_eq!((v, a, f), (8, 2, 0));
        assert_eq!(pool.count(FleetUnitKind::VanguardInterceptor), 2);
        assert_eq!(pool.count(FleetUnitKind::AegisSupportDrone), 2);
        assert_eq!(pool.count(FleetUnitKind::SiegeFrigate), 5);
        assert_eq!(pool.total(), 9);
        assert_eq!(pool.total_supply(), pool.total_units());

        // Zero max_total withdraws nothing
        assert_eq!(pool.take_mixed(99, 99, 99, 0), (0, 0, 0));
        assert_eq!(pool.total(), 9);

        // clamp_each and TransitSquad count_by_kind parity
        pool.clamp_each(3);
        assert_eq!(pool.to_tuple(), (2, 2, 3));
        let squad = TransitSquad {
            id: 1,
            from_sector: SectorId::FrontierBay,
            to_sector: SectorId::AmberBelt,
            target_hub_id: Some(7),
            units: vec![
                SavedFleetUnit {
                    kind: FleetUnitKind::VanguardInterceptor,
                    hp: 100.0,
                    shield: 100.0,
                },
                SavedFleetUnit {
                    kind: FleetUnitKind::SiegeFrigate,
                    hp: 100.0,
                    shield: 100.0,
                },
                SavedFleetUnit {
                    kind: FleetUnitKind::VanguardInterceptor,
                    hp: 100.0,
                    shield: 100.0,
                },
            ],
            remaining_secs: 5.0,
            total_secs: 8.0,
        };
        assert_eq!(squad.total_units(), 3);
        assert_eq!(squad.count_of(FleetUnitKind::VanguardInterceptor), 2);
        assert_eq!(squad.count_of(FleetUnitKind::AegisSupportDrone), 0);
        assert_eq!(squad.count_of(FleetUnitKind::SiegeFrigate), 1);
    }

    #[test]
    fn evaluate_sweep_reinforcement_handles_thresholds_partial_depleted_and_cap() {
        let mut order = SectorSweepOrder {
            enabled: true,
            target_vanguards: 6,
            target_aegis: 2,
            target_frigates: 2,
            auto_reinforce: true,
            reinforce_threshold_ratio: 0.5,
        };
        assert_eq!(order.target_count_of(FleetUnitKind::VanguardInterceptor), 6);
        assert_eq!(order.target_pool().to_tuple(), (6, 2, 2));
        let full_reserve = EmpireReservePool {
            vanguards: 20,
            aegis_drones: 10,
            frigates: 10,
        };

        assert_eq!(
            evaluate_sweep_reinforcement(&order, 4, 1, 1, &full_reserve, 50),
            ReinforcementDecision::NotNeeded
        );
        assert_eq!(
            evaluate_sweep_reinforcement(&order, 3, 1, 1, &full_reserve, 50),
            ReinforcementDecision::Deploy {
                vanguards: 3,
                aegis_drones: 1,
                frigates: 1,
            }
        );

        let partial_reserve = EmpireReservePool {
            vanguards: 2,
            aegis_drones: 0,
            frigates: 1,
        };
        assert_eq!(
            evaluate_sweep_reinforcement(&order, 2, 1, 1, &partial_reserve, 50),
            ReinforcementDecision::Deploy {
                vanguards: 2,
                aegis_drones: 0,
                frigates: 1,
            }
        );
        assert_eq!(
            evaluate_sweep_reinforcement(&order, 2, 1, 1, &EmpireReservePool::default(), 50),
            ReinforcementDecision::ReserveDepleted
        );
        assert_eq!(
            evaluate_sweep_reinforcement(&order, 2, 0, 0, &full_reserve, 2),
            ReinforcementDecision::Deploy {
                vanguards: 2,
                aegis_drones: 0,
                frigates: 0,
            }
        );

        let manual = SectorSweepOrder {
            auto_reinforce: false,
            ..order
        };
        assert_eq!(
            evaluate_sweep_reinforcement(&manual, 1, 0, 0, &full_reserve, 50),
            ReinforcementDecision::NotNeeded
        );

        order.clear_targets();
        assert_eq!(order.target_total(), 0);
    }

    #[test]
    fn draft_sweep_composition_is_balanced_and_backfills() {
        let pool = EmpireReservePool {
            vanguards: 30,
            aegis_drones: 10,
            frigates: 10,
        };
        let (v, a, f) = draft_sweep_composition_from_reserve(&pool, 20);
        assert_eq!(v + a + f, 20);
        assert!(v >= 10 && a >= 3 && f >= 4);

        let vanguard_only = EmpireReservePool {
            vanguards: 12,
            aegis_drones: 0,
            frigates: 0,
        };
        assert_eq!(
            draft_sweep_composition_from_reserve(&vanguard_only, 15),
            (12, 0, 0)
        );
    }
}
