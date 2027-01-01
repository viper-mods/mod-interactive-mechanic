//! Interactive Mechanic (`viper_interactive_mechanic` v0.1.0-beta.2):
//! Hands-on FiveM-inspired vehicle mechanic mod for GTA VI `1.0.2.1`.
//!
//! Walk around any vehicle on foot to inspect and work on exact physical parts by GTA VI skeleton
//! bone proximity (Engine Bay, Doors, Hood, Trunk, Wheels/Tires, Windows, Exhaust): physically
//! detach and bolt on brand-new individual panels with surgical state preservation, unbolt/mount
//! individual tires or upgrade to bulletproof tires, rebuild smoking engines, tune ECU stages,
//! install/remove live native vehicle custom parts right outside the car, wash & respray, and
//! complete paid Customer Work Orders with live checklists, map blips, and persistent Career Ranks.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod core_logic;
mod natives;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use viper::button_prompt::ButtonPrompt;
use viper::menu::{Event, Menu, MenuHandler, Page, Row};
use viper::{
    Args, Blip, BlipType, Error, Flow, Game, Item, Key, Mod, Model, PadButton, Result,
    ScriptHandle, Subtitle, TaskId, Value, Vec3, Vehicle,
};

use crate::core_logic::{
    bounded_crouch_ms, format_progress_bar, group_custom_slots, prompts_for_zone,
    resolve_closest_zone, CareerStats, DoorSlot, JobTier, MechanicConfig, MechanicOp, Pt3,
    SurgicalRestorePlan, TuneStage, VehicleDiagnostics, WheelSlot, WindowSlot, WorkOrderProgress,
    ZoneHit, ZonePrompts, PROMPT_RADIUS_DEFAULT_M, RESPRAY_PRESETS, TUNE_STAGES,
    WORK_DURATION_DEFAULT_MS,
};

#[cfg(not(test))]
viper::register!(register);

const MOD_VERSION: &str = env!("CARGO_PKG_VERSION");

// Persistent `[mod]` settings keys (synced with `viper_interactive_mechanic.ui.html`).
const KEY_ENABLED: &str = "enabled";
const KEY_WORK_DURATION_MS: &str = "work_duration_ms";
const KEY_PROMPT_RADIUS_M: &str = "prompt_radius_m";
const KEY_PAID_PARTS: &str = "paid_parts";
const KEY_AUTO_OPEN_HOOD: &str = "auto_open_hood";
const KEY_DROP_PANELS: &str = "drop_removed_panels";
const KEY_PLAY_ANIMS: &str = "play_animations";

// Persistent `g.store()` career keys.
const STORE_JOBS: &str = "career.jobs_completed";
const STORE_INSTALLED: &str = "career.parts_installed";
const STORE_REMOVED: &str = "career.parts_removed";
const STORE_EARNED: &str = "career.total_earned";

// Context button prompt name (single unobtrusive `[E]` / `D-Pad Right` context prompt).
const PROMPT_PRIMARY: &str = "mechanic_interact";
/// Lightweight heartbeat interval (ms); avoids per-frame native spam.
const HEARTBEAT_MS: u64 = 350;

// Menu page IDs.
const PAGE_MAIN: u32 = 0;
const PAGE_DIAGNOSTICS: u32 = 1;
const PAGE_ENGINE: u32 = 2;
const PAGE_PANELS: u32 = 3;
const PAGE_WHEELS: u32 = 4;
const PAGE_CUSTOM: u32 = 5;
const PAGE_CUSTOM_SLOTS: u32 = 6;
const PAGE_CUSTOM_ITEMS: u32 = 7;
const PAGE_RESPRAY: u32 = 8;
const PAGE_WORK_ORDERS: u32 = 9;
const PAGE_SETTINGS: u32 = 10;

// Curated step presets for cycling menu rows (synced with launcher UI sliders).
const DURATION_STEPS_MS: [u32; 8] = [500, 1000, 1500, 2000, 2500, 3500, 5000, 7500];
const RADIUS_STEPS_M: [f32; 7] = [1.6, 2.0, 2.4, 2.6, 3.0, 3.8, 4.8];

/// Active timed mechanic work job.
struct ActiveJob {
    veh: ScriptHandle,
    op: MechanicOp,
    anchor: Pt3,
    started_ms: u64,
    duration_ms: u64,
    subtitle: Option<Subtitle>,
    playing_anim: bool,
}

/// Active Customer Work Order.
struct ActiveWorkOrder {
    veh: ScriptHandle,
    tier: JobTier,
    model_label: String,
    blip: Option<Blip>,
    payout: u32,
}

/// Pending async vehicle spawn for a Customer Work Order (retries cleanly across `ModelStreaming`).
struct PendingOrderSpawn {
    model: Model,
    at: Vec3,
    heading: f32,
    tier: JobTier,
    model_label: String,
    started_ms: u64,
}

/// Cached live proximity target for `[E]`/`(X)` and `[G]`/`(LB)` context prompts.
struct ProximityTarget {
    veh: ScriptHandle,
    prompts: ZonePrompts,
}

/// Row action descriptor for dynamic pages so row-index dispatch is 100% deterministic & zero-drift.
#[derive(Clone, Copy, Debug)]
enum PanelRowAction {
    Door(DoorSlot),
    OpenAllDoors,
    ShutAllDoors,
    Window(WindowSlot),
    RollDownAll,
    RollUpAll,
}

#[derive(Clone, Copy, Debug)]
enum WorkOrderRowAction {
    None,
    Waypoint,
    Abandon,
    Start(JobTier),
}

struct ModState {
    cfg: MechanicConfig,
    career: CareerStats,
    career_loaded: bool,
    heartbeat: Option<TaskId>,
    active_job: Option<ActiveJob>,
    proximity: Option<ProximityTarget>,
    work_order: Option<ActiveWorkOrder>,
    pending_spawn: Option<PendingOrderSpawn>,
    /// Selected vehicle customisation slot for `PAGE_CUSTOM_ITEMS`.
    selected_custom_slot: u32,
    /// Dynamic row maps for menu dispatch.
    panel_actions: Vec<PanelRowAction>,
    work_order_actions: Vec<WorkOrderRowAction>,
    listed_custom_items: Vec<(u32, bool)>,
    listed_custom_slots: Vec<(u32, usize, usize)>,
    /// Rolling counter to diversify spawned Customer Work Order models.
    job_seed: usize,
    /// Cached `(model_hash, display_name)` to avoid rescanning the full vehicle catalog repeatedly.
    cached_model_name: Option<(u64, String)>,
}

impl ModState {
    fn new(cfg: MechanicConfig) -> Self {
        Self {
            cfg: cfg.clamped(),
            career: CareerStats::default(),
            career_loaded: false,
            heartbeat: None,
            active_job: None,
            proximity: None,
            work_order: None,
            pending_spawn: None,
            selected_custom_slot: 0,
            panel_actions: Vec::new(),
            work_order_actions: Vec::new(),
            listed_custom_items: Vec::new(),
            listed_custom_slots: Vec::new(),
            job_seed: 0,
            cached_model_name: None,
        }
    }

    fn load_career_once(&mut self, g: &Game<'_>) {
        if self.career_loaded {
            return;
        }
        self.career_loaded = true;
        let st = g.store();
        self.career.jobs_completed = st.get_i64(STORE_JOBS).unwrap_or(0).max(0) as u32;
        self.career.parts_installed = st.get_i64(STORE_INSTALLED).unwrap_or(0).max(0) as u32;
        self.career.parts_removed = st.get_i64(STORE_REMOVED).unwrap_or(0).max(0) as u32;
        self.career.total_earned = st.get_i64(STORE_EARNED).unwrap_or(0).max(0) as u64;
    }

    fn save_career(&self, g: &Game<'_>) {
        let st = g.store();
        let _ = st.set(STORE_JOBS, self.career.jobs_completed);
        let _ = st.set(STORE_INSTALLED, self.career.parts_installed);
        let _ = st.set(STORE_REMOVED, self.career.parts_removed);
        let _ = st.set(STORE_EARNED, self.career.total_earned);
    }

    fn save_settings(&self, g: &Game<'_>) {
        let s = g.settings();
        let _ = s.set(KEY_ENABLED, self.cfg.enabled);
        let _ = s.set(KEY_WORK_DURATION_MS, self.cfg.work_duration_ms);
        let _ = s.set(KEY_PROMPT_RADIUS_M, format!("{:.1}", self.cfg.prompt_radius_m));
        let _ = s.set(KEY_PAID_PARTS, self.cfg.paid_parts);
        let _ = s.set(KEY_AUTO_OPEN_HOOD, self.cfg.auto_open_hood);
        let _ = s.set(KEY_DROP_PANELS, self.cfg.drop_removed_panels);
        let _ = s.set(KEY_PLAY_ANIMS, self.cfg.play_animations);
        let _ = s.save();
    }
}

// =================================================================================================
// Target Vehicle Resolution & Helpers
// =================================================================================================

fn to_pt3(v: Vec3) -> Pt3 {
    Pt3::new(v.x, v.y, v.z)
}

fn vehicle_display_name(g: &Game<'_>, state: &Rc<RefCell<ModState>>, veh: &Vehicle<'_>) -> String {
    if let Ok(model) = veh.model() {
        let hash = model.hash();
        if let Some((cached_h, ref cached_name)) = state.borrow().cached_model_name {
            if cached_h == hash {
                return cached_name.clone();
            }
        }
        for vm in g.vehicle_models() {
            if vm.model == model {
                let lbl = vm.label();
                if !lbl.is_empty() && viper::menu::drawable(&lbl) {
                    state.borrow_mut().cached_model_name = Some((hash, lbl.clone()));
                    return lbl;
                }
            }
        }
        let fallback = format!("{model}");
        state.borrow_mut().cached_model_name = Some((hash, fallback.clone()));
        return fallback;
    }
    String::from("Vehicle")
}

/// Finds the vehicle the mechanic is targeting:
/// 1. Vehicle the player is standing next to (within `search_radius`, closest first).
/// 2. Or the vehicle the player is currently sitting in.
fn find_target_vehicle<'g>(g: &'g Game<'_>, search_radius: f32) -> Option<Vehicle<'g>> {
    if let Ok(v) = g.nearest_vehicle(search_radius) {
        return Some(v);
    }
    let h = g
        .player()
        .ok()
        .and_then(|p| p.vehicle().ok().flatten().and_then(|v| v.handle().ok()))?;
    g.vehicle_from_handle(h)
}

fn resolve_vehicle_zone(
    g: &Game<'_>,
    veh: &Vehicle<'_>,
    diag: &VehicleDiagnostics,
    radius_m: f32,
) -> Option<ZoneHit> {
    let me = g.player().ok()?;
    let p_pos = to_pt3(me.position().ok()?);
    let v_pos = to_pt3(veh.position().ok()?);
    let [r, f, u] = veh.basis().ok()?;
    let basis = [to_pt3(r), to_pt3(f), to_pt3(u)];
    let h = veh.handle().ok()?;
    let bones = natives::sample_vehicle_bones(g, h);
    resolve_closest_zone(p_pos, v_pos, basis, &bones, diag, radius_m)
}

fn withdraw_all_prompts(g: &Game<'_>, st: &mut ModState) {
    g.withdraw_prompt(PROMPT_PRIMARY);
    st.proximity = None;
}

fn next_duration_step(cur: u32) -> u32 {
    for &step in &DURATION_STEPS_MS {
        if step > cur {
            return step;
        }
    }
    DURATION_STEPS_MS[0]
}

fn next_radius_step(cur: f32) -> f32 {
    for &step in &RADIUS_STEPS_M {
        if step > cur + 0.05 {
            return step;
        }
    }
    RADIUS_STEPS_M[0]
}

// =================================================================================================
// Paid Parts Check & Immediate / Timed Mechanic Execution
// =================================================================================================

fn check_and_charge_cost(g: &Game<'_>, cfg: &MechanicConfig, op: MechanicOp) -> Result<u32> {
    if !cfg.paid_parts {
        return Ok(0);
    }
    let cost = op.part_cost();
    if cost == 0 {
        return Ok(0);
    }
    let me = g.player()?;
    let have = me.cash().unwrap_or(0);
    if have < cost {
        let _ = g.notify(&format!(
            "Interactive Mechanic: Need ${cost} for parts (wallet has ${have}). Toggle Free Workshop in Settings if desired."
        ));
        return Err(Error::Refused("not enough wallet cash for parts"));
    }
    let _ = me.remove_item(Item::CURRENCY_CASH, cost);
    Ok(cost)
}

/// Applies the actual GTA VI native mutation for `op` on `veh`.
fn execute_op_now(
    g: &Game<'_>,
    state: &Rc<RefCell<ModState>>,
    veh_handle: ScriptHandle,
    op: MechanicOp,
) -> Result<()> {
    let Some(veh) = g.vehicle_from_handle(veh_handle) else {
        return Err(Error::EntityGone);
    };
    let h = veh.handle()?;
    let cfg = state.borrow().cfg;
    let charged = check_and_charge_cost(g, &cfg, op)?;
    let before = natives::snapshot_vehicle(g, &veh);

    match op {
        MechanicOp::OpenDoor(slot) => {
            natives::set_door_open(g, h, slot, false, false);
        }
        MechanicOp::CloseDoor(slot) => {
            natives::set_door_shut(g, h, slot, false);
        }
        MechanicOp::DetachDoor(slot) => {
            natives::set_door_broken(g, h, slot, !cfg.drop_removed_panels);
            let mut st = state.borrow_mut();
            st.career.parts_removed = st.career.parts_removed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::InstallDoor(slot) => {
            let plan = SurgicalRestorePlan::for_single_door_install(&before, slot);
            natives::set_vehicle_fixed(g, &veh);
            // Re-apply every OTHER part's saved damage/missing state after Vehicle_RequestFix ticks.
            let restore_handle = h;
            g.after(140, move |g2| {
                if let Some(v2) = g2.vehicle_from_handle(restore_handle) {
                    natives::apply_surgical_restore(g2, &v2, &plan);
                }
                Ok(())
            });
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::RemoveTyre(slot) => {
            if !veh.tyres_can_burst().unwrap_or(true) {
                let _ = veh.set_tyres_can_burst(true);
            }
            let _ = veh.burst_tyre(natives::wheel_to_sdk(slot), true, 1000.0);
            let mut st = state.borrow_mut();
            st.career.parts_removed = st.career.parts_removed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::MountTyre(slot) => {
            let _ = veh.fix_tyre(natives::wheel_to_sdk(slot));
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::MountAllTyres => {
            natives::fix_all_tyres(&veh);
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(4);
            st.save_career(g);
        }
        MechanicOp::SetBulletproofTyres(on) => {
            let _ = veh.set_tyres_can_burst(!on);
            if on {
                natives::fix_all_tyres(&veh);
                let mut st = state.borrow_mut();
                st.career.parts_installed = st.career.parts_installed.saturating_add(1);
                st.save_career(g);
            }
        }
        MechanicOp::RemoveWindow(slot) => {
            natives::remove_window(g, h, slot);
            let mut st = state.borrow_mut();
            st.career.parts_removed = st.career.parts_removed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::InstallWindow(slot) => {
            let plan = SurgicalRestorePlan::for_single_window_install(&before, slot);
            natives::set_vehicle_fixed(g, &veh);
            let restore_handle = h;
            g.after(140, move |g2| {
                if let Some(v2) = g2.vehicle_from_handle(restore_handle) {
                    natives::apply_surgical_restore(g2, &v2, &plan);
                }
                Ok(())
            });
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::ServiceEngine => {
            natives::set_engine_health(g, h, 1000.0);
            natives::set_petrol_tank_health(g, h, 1000.0);
            natives::unlock_vehicle_no_key(g, h);
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::ServicePetrolTank => {
            natives::set_petrol_tank_health(g, h, 1000.0);
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::RepairBody => {
            natives::set_body_health(g, h, 1000.0);
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::WashVehicle => {
            let _ = veh.set_dirt(0.0);
        }
        MechanicOp::FullOverhaul => {
            natives::set_vehicle_fixed(g, &veh);
            natives::set_engine_health(g, h, 1000.0);
            natives::set_body_health(g, h, 1000.0);
            natives::set_petrol_tank_health(g, h, 1000.0);
            natives::fix_all_tyres(&veh);
            let _ = veh.set_dirt(0.0);
            natives::unlock_vehicle_no_key(g, h);
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(3);
            st.save_career(g);
        }
        MechanicOp::ApplyTuneStage(idx) => {
            let st_tune = TuneStage::from_index(idx as usize);
            let _ = veh.set_power_percent(st_tune.power_pct);
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::ApplyRespray(idx) => {
            let preset = RESPRAY_PRESETS[idx as usize % RESPRAY_PRESETS.len()];
            let _ = veh.set_tint(preset.rgb.0, preset.rgb.1, preset.rgb.2);
            let _ = veh.set_dirt(0.0);
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::ToggleCustomItem { hash, install } => {
            if install {
                veh.add_custom_item(hash)?;
                let mut st = state.borrow_mut();
                st.career.parts_installed = st.career.parts_installed.saturating_add(1);
                st.save_career(g);
            } else {
                veh.remove_custom_item(hash)?;
                let mut st = state.borrow_mut();
                st.career.parts_removed = st.career.parts_removed.saturating_add(1);
                st.save_career(g);
            }
        }
    }

    if !op.is_instant() {
        natives::play_complete_chime(g);
    }

    let suffix = if charged > 0 {
        format!(" (-${charged})")
    } else {
        String::new()
    };
    let _ = g.notify(&format!("Mechanic: {}{suffix}", op.done_label()));

    // Check active Customer Work Order completion slightly after any surgical restore settles.
    let state_chk = state.clone();
    g.after(220, move |g2| {
        check_work_order_completion(g2, &state_chk);
        Ok(())
    });

    Ok(())
}

/// Starts either an instant door toggle or a timed mechanic work job.
/// Returns `Ok(true)` if an animated timed job was started (so callers from the menu can close
/// the menu immediately and release all PC/gamepad controls).
fn begin_mechanic_op(
    g: &Game<'_>,
    state: &Rc<RefCell<ModState>>,
    veh: &Vehicle<'_>,
    op: MechanicOp,
) -> Result<bool> {
    let h = veh.handle()?;
    if op.is_instant() {
        execute_op_now(g, state, h, op)?;
        return Ok(false);
    }

    let (cfg, already_busy) = {
        let st = state.borrow();
        (st.cfg, st.active_job.is_some())
    };
    if already_busy {
        let _ = g.notify("Mechanic: Finish your current repair first!");
        return Ok(false);
    }

    // Pre-check cash before starting the timed job so the player doesn't waste time.
    if cfg.paid_parts && op.part_cost() > 0 {
        let have = g.player().ok().and_then(|p| p.cash().ok()).unwrap_or(0);
        if have < op.part_cost() {
            let _ = g.notify(&format!(
                "Mechanic: Need ${} for parts (wallet has ${have}).",
                op.part_cost()
            ));
            return Ok(false);
        }
    }

    let me = g.player()?;
    let in_car = me.vehicle().ok().flatten().is_some();

    // Auto-open hood for engine/powertrain work when configured & hood exists.
    if cfg.auto_open_hood
        && matches!(
            op,
            MechanicOp::ServiceEngine
                | MechanicOp::ServicePetrolTank
                | MechanicOp::ApplyTuneStage(_)
        )
        && natives::does_door_exist(g, h, DoorSlot::Hood)
        && !natives::is_door_broken(g, h, DoorSlot::Hood)
    {
        natives::set_door_open(g, h, DoorSlot::Hood, false, false);
    }

    // If the player is seated inside the vehicle, apply directly without starting a foot timer.
    if in_car {
        execute_op_now(g, state, h, op)?;
        return Ok(false);
    }

    let anchor = to_pt3(me.position()?);

    // Optional bounded crouch on low wheel/tire work ONLY (never infinite scenarios or Ped::face
    // which lock PC/gamepad locomotion!).
    let mut playing_anim = false;
    if cfg.play_animations && natives::should_crouch_for(op.anim_kind()) {
        natives::start_bounded_crouch(g, bounded_crouch_ms(cfg.work_duration_ms));
        playing_anim = true;
    }

    let bar = format_progress_bar(0.0, 12);
    let sub = g.subtitle(&format!("{bar}  {}", op.progress_label()), 600).ok();

    let mut st = state.borrow_mut();
    withdraw_all_prompts(g, &mut st);
    st.active_job = Some(ActiveJob {
        veh: h,
        op,
        anchor,
        started_ms: g.now_ms(),
        duration_ms: cfg.work_duration_ms as u64,
        subtitle: sub,
        playing_anim,
    });
    Ok(true)
}

fn cancel_active_job(g: &Game<'_>, st: &mut ModState, reason: Option<&str>) {
    if let Some(job) = st.active_job.take() {
        if let Some(sub) = job.subtitle {
            g.remove_subtitle(sub);
        }
        if job.playing_anim {
            natives::clear_mechanic_tasks(g);
        }
        if let Some(msg) = reason {
            let _ = g.notify(msg);
        }
    }
}

// =================================================================================================
// Customer Work Orders
// =================================================================================================

fn start_work_order(g: &Game<'_>, state: &Rc<RefCell<ModState>>, tier: JobTier) -> Result<()> {
    {
        let mut st = state.borrow_mut();
        if let Some(old) = st.work_order.take() {
            if let Some(b) = old.blip {
                let _ = g.remove_blip(b);
            }
        }
        st.pending_spawn = None;
    }

    let me = g.player()?;
    let spawn_pos = me.ahead(6.5)?;
    let heading = me.heading().unwrap_or(0.0) + core::f32::consts::FRAC_PI_2;

    let seed = {
        let mut st = state.borrow_mut();
        let s = st.job_seed;
        st.job_seed = st.job_seed.wrapping_add(1);
        s
    };

    let queries = tier.vehicle_queries();
    let mut picked = None;
    for offset in 0..queries.len() {
        let q = queries[(seed + offset) % queries.len()];
        let matches = g.find_vehicle_models(q);
        if let Some(vm) = matches.into_iter().next() {
            picked = Some(vm);
            break;
        }
    }
    let vm = picked
        .or_else(|| g.vehicle_models().into_iter().next())
        .ok_or(Error::NotFound)?;

    let label = vm.label();
    match g.spawn_vehicle(vm.model, spawn_pos, heading) {
        Ok(veh) => {
            // Defer damage setup slightly so RAGE finishes initial vehicle finalization cleanly.
            if let Ok(h) = veh.handle() {
                let st_after = state.clone();
                let lbl = label.clone();
                g.after(450, move |g2| {
                    if let Some(v2) = g2.vehicle_from_handle(h) {
                        setup_damaged_customer_car(g2, &st_after, &v2, tier, lbl.clone());
                    }
                    Ok(())
                });
            }
            let _ = g.notify(&format!(
                "Work Order ({}) accepted: preparing customer {label}...",
                tier.name()
            ));
        }
        Err(Error::ModelStreaming) => {
            state.borrow_mut().pending_spawn = Some(PendingOrderSpawn {
                model: vm.model,
                at: spawn_pos,
                heading,
                tier,
                model_label: label.clone(),
                started_ms: g.now_ms(),
            });
            let _ = g.notify(&format!(
                "Work Order ({}) accepted: streaming customer {label}...",
                tier.name()
            ));
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

fn setup_damaged_customer_car(
    g: &Game<'_>,
    state: &Rc<RefCell<ModState>>,
    veh: &Vehicle<'_>,
    tier: JobTier,
    model_label: String,
) {
    let Ok(h) = veh.handle() else { return };
    natives::unlock_vehicle_no_key(g, h);
    let _ = veh.set_engine_on(false, true, false);
    natives::set_engine_health(g, h, tier.target_engine_hp());
    natives::set_body_health(g, h, tier.target_body_hp());
    natives::set_petrol_tank_health(g, h, tier.target_engine_hp().max(400.0));
    let _ = veh.set_dirt(tier.dirt_level());

    for &door in tier.doors_to_break() {
        if natives::does_door_exist(g, h, door) {
            natives::set_door_broken(g, h, door, true);
        }
    }
    for &wheel in tier.tyres_to_burst() {
        let _ = veh.burst_tyre(natives::wheel_to_sdk(wheel), true, 1000.0);
    }
    for &win in tier.windows_to_remove() {
        natives::remove_window(g, h, win);
    }

    let blip = g.add_blip_on_vehicle(BlipType::CAR, veh).ok();
    if let Some(b) = blip {
        let _ = g.set_blip_style(b, BlipType::YELLOW, true);
        let _ = g.set_blip_name(b, &format!("Customer Car: {model_label}"));
    }

    let payout = tier.base_payout();
    state.borrow_mut().work_order = Some(ActiveWorkOrder {
        veh: h,
        tier,
        model_label: model_label.clone(),
        blip,
        payout,
    });

    let _ = g.big_message(
        &format!("WORK ORDER: {}", tier.name()),
        &format!("Repair {model_label} for ${payout}"),
        3.5,
    );
    let _ = g.notify(&format!(
        "Customer dropped off a damaged {model_label}! Inspect & fix every broken part to earn ${payout}."
    ));
}

fn check_work_order_completion(g: &Game<'_>, state: &Rc<RefCell<ModState>>) {
    let check = {
        let st = state.borrow();
        st.work_order
            .as_ref()
            .map(|wo| (wo.veh, wo.payout, wo.model_label.clone(), wo.tier))
    };
    let Some((veh_h, payout, label, tier)) = check else {
        return;
    };
    let Some(veh) = g.vehicle_from_handle(veh_h) else {
        let mut st = state.borrow_mut();
        if let Some(wo) = st.work_order.take() {
            if let Some(b) = wo.blip {
                let _ = g.remove_blip(b);
            }
        }
        return;
    };

    let diag = natives::snapshot_vehicle(g, &veh);
    let prog = WorkOrderProgress::evaluate(&diag);
    if !prog.is_complete() {
        return;
    }

    let mut st = state.borrow_mut();
    if let Some(wo) = st.work_order.take() {
        if let Some(b) = wo.blip {
            let _ = g.remove_blip(b);
        }
    }
    st.career.jobs_completed = st.career.jobs_completed.saturating_add(1);
    st.career.total_earned = st.career.total_earned.saturating_add(payout as u64);
    let rank = st.career.rank_title();
    let jobs = st.career.jobs_completed;
    st.save_career(g);
    drop(st);

    if let Ok(me) = g.player() {
        let _ = me.give_cash(payout);
    }
    natives::play_complete_chime(g);
    let _ = g.big_message(
        "WORK ORDER COMPLETE",
        &format!("+${payout}  |  {} ({label})", tier.name()),
        4.0,
    );
    let _ = g.notify(&format!(
        "Paid ${payout}! Completed {jobs} job(s) — Rank: {rank}."
    ));
}

// =================================================================================================
// 350 ms Heartbeat (Timed Jobs, Async Order Spawns, Walk-Around Prompts)
// =================================================================================================

fn mechanic_heartbeat(g: &Game<'_>, state: &Rc<RefCell<ModState>>) -> Result<Flow> {
    {
        let mut st = state.borrow_mut();
        st.load_career_once(g);
    }

    let now = g.now_ms();

    // 1. Poll pending Customer Work Order vehicle spawn across ModelStreaming.
    let pending = state.borrow().pending_spawn.as_ref().map(|p| {
        (
            p.model,
            p.at,
            p.heading,
            p.tier,
            p.model_label.clone(),
            p.started_ms,
        )
    });
    if let Some((model, at, heading, tier, label, started_ms)) = pending {
        if now.saturating_sub(started_ms) > 8_000 {
            state.borrow_mut().pending_spawn = None;
            let _ = g.notify("Mechanic: Customer vehicle model stream timed out — try again.");
        } else {
            match g.spawn_vehicle(model, at, heading) {
                Ok(veh) => {
                    state.borrow_mut().pending_spawn = None;
                    if let Ok(h) = veh.handle() {
                        let st_after = state.clone();
                        g.after(450, move |g2| {
                            if let Some(v2) = g2.vehicle_from_handle(h) {
                                setup_damaged_customer_car(g2, &st_after, &v2, tier, label.clone());
                            }
                            Ok(())
                        });
                    }
                }
                Err(Error::ModelStreaming) => {}
                Err(_) => {
                    state.borrow_mut().pending_spawn = None;
                    let _ = g.notify("Mechanic: Could not spawn customer vehicle here.");
                }
            }
        }
    }

    // 2. Advance active timed mechanic job.
    let job_done = {
        let mut st = state.borrow_mut();
        if let Some(job) = st.active_job.as_mut() {
            let Ok(me) = g.player() else {
                cancel_active_job(g, &mut st, None);
                return Ok(Flow::Continue);
            };
            let moved_far = me
                .position()
                .ok()
                .map(to_pt3)
                .is_some_and(|p| p.dist(job.anchor) > 3.5);
            let entered_car = me.vehicle().ok().flatten().is_some();
            if moved_far || entered_car || g.vehicle_from_handle(job.veh).is_none() {
                cancel_active_job(g, &mut st, Some("Mechanic: Repair cancelled."));
                None
            } else {
                let elapsed = now.saturating_sub(job.started_ms);
                if elapsed >= job.duration_ms {
                    let finished = st.active_job.take();
                    if let Some(f) = finished {
                        if let Some(sub) = f.subtitle {
                            g.remove_subtitle(sub);
                        }
                        if f.playing_anim {
                            natives::clear_mechanic_tasks(g);
                        }
                        Some((f.veh, f.op))
                    } else {
                        None
                    }
                } else {
                    let frac = (elapsed as f32) / (job.duration_ms.max(1) as f32);
                    let bar = format_progress_bar(frac, 12);
                    let text = format!("{bar}  {}", job.op.progress_label());
                    if let Some(old) = job.subtitle.take() {
                        g.remove_subtitle(old);
                    }
                    job.subtitle = g.subtitle(&text, 550).ok();
                    None
                }
            }
        } else {
            None
        }
    };

    if let Some((veh_h, op)) = job_done {
        let _ = execute_op_now(g, state, veh_h, op);
        return Ok(Flow::Continue);
    }

    // 3. Walk-around proximity detection when on foot near a vehicle (skipped while any menu is open).
    let (enabled, radius, busy) = {
        let st = state.borrow();
        (
            st.cfg.enabled,
            st.cfg.prompt_radius_m,
            st.active_job.is_some(),
        )
    };
    if !enabled || busy || viper::host::any_menu_blocking() {
        let mut st = state.borrow_mut();
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        return Ok(Flow::Continue);
    }

    let Ok(me) = g.player() else {
        return Ok(Flow::Continue);
    };
    if me.vehicle().ok().flatten().is_some() {
        let mut st = state.borrow_mut();
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        return Ok(Flow::Continue);
    }

    let Ok(veh) = g.nearest_vehicle(radius + 3.5) else {
        let mut st = state.borrow_mut();
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        return Ok(Flow::Continue);
    };

    let Ok(veh_h) = veh.handle() else {
        return Ok(Flow::Continue);
    };
    let diag = natives::snapshot_vehicle(g, &veh);
    let Some(hit) = resolve_vehicle_zone(g, &veh, &diag, radius) else {
        let mut st = state.borrow_mut();
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        return Ok(Flow::Continue);
    };

    let prompts = prompts_for_zone(hit.zone, &diag);
    let _ = g.offer_prompt(PROMPT_PRIMARY, &prompts.primary_label);

    state.borrow_mut().proximity = Some(ProximityTarget { veh: veh_h, prompts });

    Ok(Flow::Continue)
}

// =================================================================================================
// Multi-Page Interactive Mechanic Mod Menu
// =================================================================================================

struct MechanicMenu {
    state: Rc<RefCell<ModState>>,
}

impl MechanicMenu {
    fn target_vehicle<'g>(&self, g: &'g Game<'_>) -> Option<Vehicle<'g>> {
        let rad = self.state.borrow().cfg.prompt_radius_m;
        find_target_vehicle(g, rad + 4.5)
    }

    /// Runs `op` on `veh` and immediately closes the mod menu whenever a timed job starts so
    /// PC & gamepad controls unlock immediately while the player works on the vehicle.
    fn run_op(&self, g: &Game<'_>, m: &mut Menu, veh: &Vehicle<'_>, op: MechanicOp) -> bool {
        if matches!(begin_mechanic_op(g, &self.state, veh, op), Ok(true)) {
            m.close();
            true
        } else {
            false
        }
    }

    fn build_main_page(&self, g: &Game<'_>) -> Page {
        let (enabled, prompt_radius_m, paid_parts, career, wo_veh) = {
            let st = self.state.borrow();
            (
                st.cfg.enabled,
                st.cfg.prompt_radius_m,
                st.cfg.paid_parts,
                st.career,
                st.work_order.as_ref().map(|w| w.veh),
            )
        };
        let target = self.target_vehicle(g);
        let (veh_detail, veh_desc) = if let Some(ref v) = target {
            let name = vehicle_display_name(g, &self.state, v);
            let diag = natives::snapshot_vehicle(g, v);
            let zone_txt = resolve_vehicle_zone(g, v, &diag, prompt_radius_m)
                .map(|z| z.zone.label())
                .unwrap_or("Nearby");
            (
                format!("{}% Cond", diag.overall_condition_pct()),
                format!(
                    "{name} | Zone: {zone_txt} | Eng {}% | Body {}% | Missing Panels: {} | Flat Tires: {}",
                    diag.engine_pct(),
                    diag.body_pct(),
                    diag.broken_door_count(),
                    diag.burst_tyre_count()
                ),
            )
        } else {
            (
                String::from("No Vehicle"),
                String::from("Walk near any vehicle (or start a Customer Work Order below) to inspect and wrench on it."),
            )
        };

        let wo_detail = if let Some(veh_h) = wo_veh {
            if let Some(v) = g.vehicle_from_handle(veh_h) {
                let p = WorkOrderProgress::evaluate(&natives::snapshot_vehicle(g, &v));
                format!("Active ({}/{})", p.done_items, p.total_items)
            } else {
                String::from("Active")
            }
        } else {
            format!("{} jobs", career.jobs_completed)
        };

        let rows = vec![
            Row::toggle("Mechanic Walk-Around Mode", enabled).description(
                "Shows a single non-conflicting context prompt ([E] / D-Pad Right) as you walk around a vehicle's engine, doors, hood, trunk, and wheels.",
            ),
            Row::submenu("Live Diagnostics & Inspection")
                .detail(veh_detail)
                .description(veh_desc),
            Row::submenu("Engine Bay & Powertrain")
                .detail(if target.is_some() {
                    "Hood / Engine / ECU"
                } else {
                    "No Car"
                })
                .description(
                    "Pop/detach/install hood, rebuild smoking engines & fuel tanks, toggle ignition, and flash ECU/Turbo tunes.",
                ),
            Row::submenu("Body Panels & Glass")
                .detail("Doors / Hood / Trunk")
                .description(
                    "Physically detach individual doors, hood, or trunk and bolt on brand-new replacement panels or windows without wiping other damage.",
                ),
            Row::submenu("Wheels & Tires")
                .detail("FL / FR / RL / RR")
                .description(
                    "Unbolt tires down to the bare rim, mount fresh tires one-by-one, or upgrade to Bulletproof Kevlar tires.",
                ),
            Row::submenu("Performance, Custom Parts & Paint")
                .detail("Mods / Paint / Wash")
                .description(
                    "Install/remove live native GTA VI vehicle custom parts right outside the car, apply shop respray presets, wash & detail, or run a Full Overhaul.",
                ),
            Row::submenu("Customer Work Orders & Career")
                .detail(wo_detail)
                .description(format!(
                    "Rank: {} | Parts Installed: {} | Removed: {} | Earned: ${}",
                    career.rank_title(),
                    career.parts_installed,
                    career.parts_removed,
                    career.total_earned
                )),
            Row::submenu("Workshop Settings")
                .detail(if paid_parts {
                    "Paid Parts"
                } else {
                    "Free Shop"
                })
                .description(
                    "Configure work duration, prompt radius, paid vs free parts, auto-open hood, dropped panels, and optional wheel crouch.",
                ),
            Row::action("Cancel Job & Clear Ped Tasks (Unstuck)")
                .detail("Reset")
                .description(
                    "Cancels any active mechanic job, clears prompts, releases ped tasks, and closes this menu if controls ever feel stuck.",
                ),
        ];
        Page::new(
            PAGE_MAIN,
            format!("Interactive Mechanic v{MOD_VERSION}"),
            rows,
        )
    }

    fn build_diagnostics_page(&self, g: &Game<'_>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            return Page::new(
                PAGE_DIAGNOSTICS,
                "Live Diagnostics",
                vec![Row::action("No vehicle nearby")
                    .description("Walk next to a vehicle or spawn a Customer Work Order first.")],
            );
        };
        let name = vehicle_display_name(g, &self.state, &veh);
        let d = natives::snapshot_vehicle(g, &veh);
        let rows = vec![
            Row::action("Target Vehicle")
                .detail(format!("{}% Overall", d.overall_condition_pct()))
                .description(format!(
                    "{name} (Driveable: {})",
                    if d.driveable { "Yes" } else { "No" }
                )),
            Row::action("Engine Health")
                .detail(format!("{}% ({})", d.engine_pct(), d.engine_status_label()))
                .description("Select to rebuild engine & change oil back to 100%."),
            Row::action("Body / Chassis Health")
                .detail(format!("{}%", d.body_pct()))
                .description("Select to repair body & chassis health to 100%."),
            Row::action("Fuel Tank & Lines")
                .detail(format!("{}%", d.petrol_pct()))
                .description("Select to patch fuel tank back to 100%."),
            Row::action("Body Panels (Doors / Hood / Trunk)")
                .detail(format!("{} missing", d.broken_door_count()))
                .description(
                    "Use Body Panels & Glass menu or walk up to any panel to detach/install individually.",
                ),
            Row::action("Wheels & Tires")
                .detail(format!(
                    "{} flat / {} wheels",
                    d.burst_tyre_count(),
                    d.wheel_count
                ))
                .description("Select to mount fresh tires on all wheels."),
            Row::action("Windows & Headlights")
                .detail(format!(
                    "{} broken glass | {} bad lights",
                    d.broken_window_count(),
                    d.damaged_headlight_count()
                ))
                .description("Missing/smashed windows and headlights."),
            Row::action("Exterior Cleanliness")
                .detail(format!("{}% Dirt", d.dirt_pct()))
                .description("Select to wash & detail vehicle spotless."),
            Row::action("Run Full Workshop Overhaul")
                .detail("Restore All")
                .description(
                    "Complete rebuild: engine, body, fuel tank, all missing doors/hood/trunk, all windows, all tires, and showroom wash.",
                ),
        ];
        Page::new(PAGE_DIAGNOSTICS, format!("Diagnostics: {name}"), rows)
    }

    fn build_engine_page(&self, g: &Game<'_>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            return Page::new(
                PAGE_ENGINE,
                "Engine Bay & Powertrain",
                vec![Row::action("No vehicle nearby")],
            );
        };
        let d = natives::snapshot_vehicle(g, &veh);
        let hood = DoorSlot::Hood;
        let hood_status = if d.door_broken[hood.index()] {
            "MISSING"
        } else if d.door_open[hood.index()] {
            "Open"
        } else {
            "Closed"
        };
        let tune = TuneStage::from_index(TuneStage::closest_index(d.power_pct));

        let rows = vec![
            Row::action(if d.door_broken[hood.index()] {
                "Install Brand-New Hood"
            } else if d.door_open[hood.index()] {
                "Close Hood"
            } else {
                "Pop / Open Hood"
            })
            .detail(hood_status)
            .description("Opens/closes the hood, or bolts on a brand-new replacement hood if removed."),
            Row::action(if d.door_broken[hood.index()] {
                "Hood Already Detached"
            } else {
                "Detach / Remove Hood"
            })
            .detail(if d.door_broken[hood.index()] {
                "Removed"
            } else {
                "Unbolt"
            })
            .description("Physically removes the hood from the engine bay."),
            Row::action("Rebuild Engine & Oil Service")
                .detail(format!("{}%", d.engine_pct()))
                .description(
                    "Restores engine health & fuel system to 100% (auto-opens hood if enabled).",
                ),
            Row::action("Patch Fuel Tank & Lines")
                .detail(format!("{}%", d.petrol_pct()))
                .description("Repairs petrol tank leaks and restores tank integrity to 100%."),
            Row::action("Cycle ECU / Turbo Tune Stage")
                .detail(format!("{} ({})", tune.name, tune.detail))
                .description(
                    "Select to install the next ECU / Turbo stage (Stock -> Street -> Sport -> Race -> Twin-Turbo -> Stage 5 Drag +100%).",
                ),
            Row::toggle("Engine Running", d.engine_on)
                .description("Start or shut down the engine while working under the hood."),
            Row::action("Unlock Doors & Clear Immobiliser")
                .detail("No Key")
                .description(
                    "Unlocks vehicle doors and clears immobiliser so you can test-drive customer or salvaged cars.",
                ),
        ];
        Page::new(PAGE_ENGINE, "Engine Bay & Powertrain", rows)
    }

    fn build_panels_page(&self, g: &Game<'_>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            self.state.borrow_mut().panel_actions.clear();
            return Page::new(
                PAGE_PANELS,
                "Body Panels & Glass",
                vec![Row::action("No vehicle nearby")],
            );
        };
        let d = natives::snapshot_vehicle(g, &veh);
        let mut rows = Vec::new();
        let mut actions = Vec::new();

        for slot in DoorSlot::ALL {
            let i = slot.index();
            if !d.door_exists[i] && !d.door_broken[i] {
                continue;
            }
            let (label, detail, desc) = if d.door_broken[i] {
                (
                    format!("Install New {}", slot.name()),
                    String::from("MISSING"),
                    String::from("Bolts a brand-new panel onto the chassis while keeping all other missing panels, burst tires, and wear untouched."),
                )
            } else {
                let st_txt = if d.door_open[i] { "Open" } else { "Intact" };
                (
                    format!("Detach / Remove {}", slot.name()),
                    String::from(st_txt),
                    String::from("Physically unbolts this panel from the vehicle."),
                )
            };
            rows.push(Row::action(label).detail(detail).description(desc));
            actions.push(PanelRowAction::Door(slot));
        }

        rows.push(
            Row::action("Open All Intact Panels & Doors")
                .detail("Inspect")
                .description("Swings open every attached door, hood, and trunk for full inspection."),
        );
        actions.push(PanelRowAction::OpenAllDoors);

        rows.push(
            Row::action("Shut All Doors, Hood & Trunk")
                .detail("Close")
                .description("Closes every open door, hood, and trunk."),
        );
        actions.push(PanelRowAction::ShutAllDoors);

        for win in WindowSlot::ALL {
            let intact = d.window_intact[win.index()];
            let label = if intact {
                format!("Remove {}", win.name())
            } else {
                format!("Install New {}", win.name())
            };
            rows.push(
                Row::action(label)
                    .detail(if intact { "Intact" } else { "BROKEN" })
                    .description("Remove or surgically reinstall this window pane."),
            );
            actions.push(PanelRowAction::Window(win));
        }

        rows.push(
            Row::action("Roll Down All Side Windows")
                .description("Rolls down all 4 side windows."),
        );
        actions.push(PanelRowAction::RollDownAll);

        rows.push(
            Row::action("Roll Up All Side Windows").description("Rolls up all 4 side windows."),
        );
        actions.push(PanelRowAction::RollUpAll);

        self.state.borrow_mut().panel_actions = actions;
        Page::new(PAGE_PANELS, "Body Panels & Glass", rows)
    }

    fn build_wheels_page(&self, g: &Game<'_>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            return Page::new(
                PAGE_WHEELS,
                "Wheels & Tires",
                vec![Row::action("No vehicle nearby")],
            );
        };
        let d = natives::snapshot_vehicle(g, &veh);
        let mut rows = Vec::new();

        for slot in WheelSlot::ALL {
            let i = slot.index();
            let (label, detail) = if d.tyre_burst[i] {
                (
                    format!("Mount Fresh {}", slot.name()),
                    if d.tyre_on_rim[i] { "ON RIM" } else { "FLAT" },
                )
            } else {
                (format!("Unbolt / Remove {}", slot.name()), "Intact")
            };
            rows.push(
                Row::action(label)
                    .detail(detail)
                    .description("Unbolt a tire down to the bare rim or mount a fresh replacement tire."),
            );
        }

        rows.push(
            Row::action("Mount All 4 Fresh Tires")
                .detail(format!("{} flat", d.burst_tyre_count()))
                .description("Replaces every flat or unbolted tire on the vehicle."),
        );
        rows.push(
            Row::toggle("Bulletproof Kevlar Tires", d.bulletproof_tyres).description(
                "Upgrades the vehicle's tires so they cannot burst from gunfire or spike strips.",
            ),
        );

        Page::new(PAGE_WHEELS, "Wheels & Tires", rows)
    }

    fn build_custom_page(&self, g: &Game<'_>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            return Page::new(
                PAGE_CUSTOM,
                "Performance, Parts & Paint",
                vec![Row::action("No vehicle nearby")],
            );
        };
        let d = natives::snapshot_vehicle(g, &veh);
        let custom_count = veh.custom_items().map(|v| v.len()).unwrap_or(0);
        let tune = TuneStage::from_index(TuneStage::closest_index(d.power_pct));

        let rows = vec![
            Row::action("Cycle ECU / Turbo Tune Stage")
                .detail(format!("{} ({})", tune.name, tune.detail))
                .description(
                    "Select to install the next ECU / Turbo stage right outside the car (Stock up to +100% Stage 5 Drag).",
                ),
            Row::submenu("Native Vehicle Custom Parts (By Slot)")
                .detail(format!("{custom_count} parts"))
                .description(
                    "Browse & install/remove GTA VI's real native customisation parts for this exact vehicle right outside the car.",
                ),
            Row::submenu("Shop Respray & Paint Presets")
                .detail(format!("{} colors", RESPRAY_PRESETS.len()))
                .description("Apply curated workshop paint/tint finishes right on the spot."),
            Row::action("Wash & Detail Exterior")
                .detail(format!("{}% Dirt", d.dirt_pct()))
                .description(
                    "Washes mud, grime, and dust off the vehicle bodywork with a buffing rag animation.",
                ),
            Row::action("Repair Body & Chassis")
                .detail(format!("{}%", d.body_pct()))
                .description("Restores body health to 100%."),
            Row::action("Full Showroom Overhaul")
                .detail("Restore All")
                .description(
                    "Rebuilds engine, body, fuel tank, all missing panels & windows, all tires, and washes clean.",
                ),
        ];
        Page::new(PAGE_CUSTOM, "Performance, Parts & Paint", rows)
    }

    fn build_custom_slots_page(&self, g: &Game<'_>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            self.state.borrow_mut().listed_custom_slots.clear();
            return Page::new(
                PAGE_CUSTOM_SLOTS,
                "Vehicle Custom Parts",
                vec![Row::action("No vehicle nearby")],
            );
        };
        let items = veh.custom_items().unwrap_or_default();
        let flat: Vec<(u32, u32, bool)> = items
            .iter()
            .map(|it| (it.hash, it.slot, it.installed))
            .collect();
        let grouped = group_custom_slots(&flat);
        self.state.borrow_mut().listed_custom_slots = grouped.clone();

        if grouped.is_empty() {
            return Page::new(
                PAGE_CUSTOM_SLOTS,
                "Vehicle Custom Parts",
                vec![Row::action("No customisable part slots on this vehicle")
                    .description("This vehicle model has no native appearance customisation items.")],
            );
        }

        let rows: Vec<Row> = grouped
            .iter()
            .map(|&(slot_id, total, installed)| {
                Row::submenu(format!("Part Slot #{slot_id}"))
                    .detail(format!("{installed}/{total} fitted"))
                    .description(format!(
                        "Browse {total} native GTA VI customisation items in Slot #{slot_id}."
                    ))
            })
            .collect();
        Page::new(PAGE_CUSTOM_SLOTS, "Custom Parts By Slot", rows)
    }

    fn build_custom_items_page(&self, g: &Game<'_>) -> Page {
        let slot_id = self.state.borrow().selected_custom_slot;
        let Some(veh) = self.target_vehicle(g) else {
            self.state.borrow_mut().listed_custom_items.clear();
            return Page::new(
                PAGE_CUSTOM_ITEMS,
                format!("Slot #{slot_id}"),
                vec![Row::action("No vehicle nearby")],
            );
        };
        let items: Vec<(u32, bool)> = veh
            .custom_items()
            .unwrap_or_default()
            .into_iter()
            .filter(|it| it.slot == slot_id)
            .map(|it| (it.hash, it.installed))
            .collect();
        self.state.borrow_mut().listed_custom_items = items.clone();

        let rows: Vec<Row> = items
            .iter()
            .enumerate()
            .map(|(i, &(hash, installed))| {
                let action_word = if installed { "Remove" } else { "Install" };
                Row::action(format!("{action_word} Part #{} ({hash:#010X})", i + 1))
                    .detail(if installed { "INSTALLED" } else { "Available" })
                    .marked(installed)
                    .description(
                        "Select to bolt this native GTA VI vehicle part on or unbolt it right outside the car.",
                    )
            })
            .collect();
        Page::new(PAGE_CUSTOM_ITEMS, format!("Slot #{slot_id} Parts"), rows)
    }

    fn build_respray_page(&self) -> Page {
        let rows: Vec<Row> = RESPRAY_PRESETS
            .iter()
            .map(|p| {
                Row::action(p.name)
                    .detail(format!("RGB({},{},{})", p.rgb.0, p.rgb.1, p.rgb.2))
                    .description("Applies this workshop paint tint and washes the exterior clean.")
            })
            .collect();
        Page::new(PAGE_RESPRAY, "Shop Respray & Paint", rows)
    }

    fn build_work_orders_page(&self, g: &Game<'_>) -> Page {
        let (active_wo, career) = {
            let st = self.state.borrow();
            let wo = st
                .work_order
                .as_ref()
                .map(|w| (w.veh, w.tier, w.model_label.clone(), w.payout));
            (wo, st.career)
        };
        let mut rows = Vec::new();
        let mut actions = Vec::new();

        if let Some((veh_h, tier, label, payout)) = active_wo {
            if let Some(v) = g.vehicle_from_handle(veh_h) {
                let diag = natives::snapshot_vehicle(g, &v);
                let prog = WorkOrderProgress::evaluate(&diag);
                rows.push(
                    Row::action(format!("Active: {label} ({})", tier.name()))
                        .detail(format!("{}% | ${payout}", prog.pct()))
                        .description("Select to set GPS waypoint to the customer vehicle."),
                );
                actions.push(WorkOrderRowAction::Waypoint);

                let mark = |ok: bool| if ok { "DONE" } else { "FIX" };
                rows.push(
                    Row::action("Checklist: Engine & Body")
                        .detail(format!(
                            "Eng {} / Body {}",
                            mark(prog.engine_ok),
                            mark(prog.body_ok)
                        ))
                        .description("Restore engine and body health to >= 95%."),
                );
                actions.push(WorkOrderRowAction::None);

                rows.push(
                    Row::action("Checklist: Panels, Tires & Glass")
                        .detail(format!(
                            "Doors {} | Tires {} | Glass {}",
                            mark(prog.doors_ok),
                            mark(prog.tyres_ok),
                            mark(prog.windows_ok)
                        ))
                        .description(
                            "Replace every missing door/hood/trunk, burst tire, and broken window.",
                        ),
                );
                actions.push(WorkOrderRowAction::None);

                rows.push(
                    Row::action("Checklist: Exterior Wash")
                        .detail(mark(prog.wash_ok))
                        .description("Wash exterior grime below 15% dirt to complete the order."),
                );
                actions.push(WorkOrderRowAction::None);

                rows.push(
                    Row::action("Abandon Current Work Order")
                        .detail("Cancel")
                        .description(
                            "Clears the active job blip and lets you accept a new customer car.",
                        ),
                );
                actions.push(WorkOrderRowAction::Abandon);
            }
        }

        for tier in JobTier::ALL {
            rows.push(
                Row::action(format!("Accept Job: {}", tier.name()))
                    .detail(format!("+${}", tier.base_payout()))
                    .description(format!(
                        "Spawns a damaged customer car nearby ({} missing panels, {} flat tires, {}% engine). Repair everything to earn ${}!",
                        tier.doors_to_break().len(),
                        tier.tyres_to_burst().len(),
                        (tier.target_engine_hp() / 10.0) as u32,
                        tier.base_payout()
                    )),
            );
            actions.push(WorkOrderRowAction::Start(tier));
        }

        rows.push(
            Row::action("Mechanic Career Rank")
                .detail(career.rank_title())
                .description(format!(
                    "Jobs Completed: {} | Parts Installed: {} | Parts Removed: {} | Lifetime Earnings: ${}",
                    career.jobs_completed,
                    career.parts_installed,
                    career.parts_removed,
                    career.total_earned
                )),
        );
        actions.push(WorkOrderRowAction::None);

        self.state.borrow_mut().work_order_actions = actions;
        Page::new(PAGE_WORK_ORDERS, "Customer Work Orders", rows)
    }

    fn build_settings_page(&self) -> Page {
        let cfg = self.state.borrow().cfg;
        let rows = vec![
            Row::action("Repair / Install Duration")
                .detail(format!("{:.1}s", cfg.work_duration_ms as f32 / 1000.0))
                .description(
                    "Select to cycle timed wrench/repair/install duration (0.5s to 7.5s). Fine-tune in VIper Launcher UI.",
                ),
            Row::action("Walk-Around Prompt Radius")
                .detail(format!("{:.1}m", cfg.prompt_radius_m))
                .description(
                    "Select to cycle proximity radius from vehicle part bones (1.6m to 4.8m).",
                ),
            Row::toggle("Paid Replacement Parts", cfg.paid_parts).description(
                "OFF = Free Workshop sandbox. ON = Deducts part prices from wallet cash.",
            ),
            Row::toggle("Auto-Open Hood on Engine Work", cfg.auto_open_hood).description(
                "Automatically pops the hood when servicing engine, fuel tank, or ECU tune.",
            ),
            Row::toggle("Drop Removed Panels on Ground", cfg.drop_removed_panels).description(
                "ON = Detached doors/hood/trunk drop physically on the ground. OFF = Cleanly unbolted into workshop.",
            ),
            Row::toggle("Crouch During Wheel Work", cfg.play_animations).description(
                "Optional short bounded crouch while changing tires (OFF by default so movement & camera stay 100% free).",
            ),
        ];
        Page::new(PAGE_SETTINGS, "Workshop Settings", rows)
    }

    fn refresh_current_page(&self, g: &Game<'_>, m: &mut Menu) {
        let Some(page_id) = m.page().map(|p| p.id) else {
            return;
        };
        let fresh = match page_id {
            PAGE_MAIN => self.build_main_page(g),
            PAGE_DIAGNOSTICS => self.build_diagnostics_page(g),
            PAGE_ENGINE => self.build_engine_page(g),
            PAGE_PANELS => self.build_panels_page(g),
            PAGE_WHEELS => self.build_wheels_page(g),
            PAGE_CUSTOM => self.build_custom_page(g),
            PAGE_CUSTOM_SLOTS => self.build_custom_slots_page(g),
            PAGE_CUSTOM_ITEMS => self.build_custom_items_page(g),
            PAGE_WORK_ORDERS => self.build_work_orders_page(g),
            PAGE_SETTINGS => self.build_settings_page(),
            _ => return,
        };
        if let Some(p) = m.page_mut() {
            p.set_rows(fresh.rows);
        }
    }
}

impl MenuHandler for MechanicMenu {
    fn open(&mut self, g: &Game<'_>) -> Result<Page> {
        self.state.borrow_mut().load_career_once(g);
        Ok(self.build_main_page(g))
    }

    fn event(&mut self, g: &Game<'_>, m: &mut Menu, event: Event) -> Result<()> {
        let mut closed = false;
        match event {
            Event::Toggled { page, row, on } => {
                match (page, row) {
                    (PAGE_MAIN, 0) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.enabled = on;
                        if !on {
                            withdraw_all_prompts(g, &mut st);
                        }
                        st.save_settings(g);
                        drop(st);
                        let _ = g.notify(&format!(
                            "Interactive Mechanic Walk-Around: {}",
                            if on { "ON" } else { "OFF" }
                        ));
                    }
                    (PAGE_ENGINE, 5) => {
                        if let Some(v) = self.target_vehicle(g) {
                            let _ = v.set_engine_on(on, false, !on);
                        }
                    }
                    (PAGE_WHEELS, 5) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::SetBulletproofTyres(on));
                        }
                    }
                    (PAGE_SETTINGS, 2) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.paid_parts = on;
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 3) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.auto_open_hood = on;
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 4) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.drop_removed_panels = on;
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 5) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.play_animations = on;
                        st.save_settings(g);
                    }
                    _ => {}
                }
                if !closed {
                    self.refresh_current_page(g, m);
                }
            }
            Event::Selected { page, row } => {
                match (page, row) {
                    // Main submenus & unstuck reset
                    (PAGE_MAIN, 1) => m.push(self.build_diagnostics_page(g)),
                    (PAGE_MAIN, 2) => m.push(self.build_engine_page(g)),
                    (PAGE_MAIN, 3) => m.push(self.build_panels_page(g)),
                    (PAGE_MAIN, 4) => m.push(self.build_wheels_page(g)),
                    (PAGE_MAIN, 5) => m.push(self.build_custom_page(g)),
                    (PAGE_MAIN, 6) => m.push(self.build_work_orders_page(g)),
                    (PAGE_MAIN, 7) => m.push(self.build_settings_page()),
                    (PAGE_MAIN, 8) => {
                        {
                            let mut st = self.state.borrow_mut();
                            cancel_active_job(g, &mut st, None);
                            withdraw_all_prompts(g, &mut st);
                        }
                        natives::clear_mechanic_tasks(g);
                        m.close();
                        closed = true;
                        let _ = g.notify(
                            "Interactive Mechanic: Active job cleared & ped tasks reset.",
                        );
                    }

                    // Diagnostics quick repairs
                    (PAGE_DIAGNOSTICS, 1) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::ServiceEngine);
                        }
                    }
                    (PAGE_DIAGNOSTICS, 2) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::RepairBody);
                        }
                    }
                    (PAGE_DIAGNOSTICS, 3) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::ServicePetrolTank);
                        }
                    }
                    (PAGE_DIAGNOSTICS, 5) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::MountAllTyres);
                        }
                    }
                    (PAGE_DIAGNOSTICS, 7) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::WashVehicle);
                        }
                    }
                    (PAGE_DIAGNOSTICS, 8) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::FullOverhaul);
                        }
                    }

                    // Engine Bay actions
                    (PAGE_ENGINE, 0) => {
                        if let Some(v) = self.target_vehicle(g) {
                            let d = natives::snapshot_vehicle(g, &v);
                            let op = if d.door_broken[DoorSlot::Hood.index()] {
                                MechanicOp::InstallDoor(DoorSlot::Hood)
                            } else if d.door_open[DoorSlot::Hood.index()] {
                                MechanicOp::CloseDoor(DoorSlot::Hood)
                            } else {
                                MechanicOp::OpenDoor(DoorSlot::Hood)
                            };
                            closed |= self.run_op(g, m, &v, op);
                        }
                    }
                    (PAGE_ENGINE, 1) => {
                        if let Some(v) = self.target_vehicle(g) {
                            let d = natives::snapshot_vehicle(g, &v);
                            if !d.door_broken[DoorSlot::Hood.index()] {
                                closed |= self.run_op(
                                    g,
                                    m,
                                    &v,
                                    MechanicOp::DetachDoor(DoorSlot::Hood),
                                );
                            }
                        }
                    }
                    (PAGE_ENGINE, 2) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::ServiceEngine);
                        }
                    }
                    (PAGE_ENGINE, 3) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::ServicePetrolTank);
                        }
                    }
                    (PAGE_ENGINE, 4) | (PAGE_CUSTOM, 0) => {
                        if let Some(v) = self.target_vehicle(g) {
                            let cur = v.power_percent().unwrap_or(0.0);
                            let next = (TuneStage::closest_index(cur) + 1) % TUNE_STAGES.len();
                            closed |= self.run_op(
                                g,
                                m,
                                &v,
                                MechanicOp::ApplyTuneStage(next as u8),
                            );
                        }
                    }
                    (PAGE_ENGINE, 6) => {
                        if let Some(v) = self.target_vehicle(g) {
                            if let Ok(h) = v.handle() {
                                natives::unlock_vehicle_no_key(g, h);
                                let _ =
                                    g.notify("Mechanic: Doors unlocked & immobiliser cleared.");
                            }
                        }
                    }

                    // Body Panels & Glass (dynamic row map)
                    (PAGE_PANELS, r) => {
                        let act = self.state.borrow().panel_actions.get(r).copied();
                        if let (Some(action), Some(v)) = (act, self.target_vehicle(g)) {
                            match action {
                                PanelRowAction::Door(slot) => {
                                    let d = natives::snapshot_vehicle(g, &v);
                                    let op = if d.door_broken[slot.index()] {
                                        MechanicOp::InstallDoor(slot)
                                    } else {
                                        MechanicOp::DetachDoor(slot)
                                    };
                                    closed |= self.run_op(g, m, &v, op);
                                }
                                PanelRowAction::OpenAllDoors => {
                                    if let Ok(h) = v.handle() {
                                        for slot in DoorSlot::ALL {
                                            if natives::does_door_exist(g, h, slot)
                                                && !natives::is_door_broken(g, h, slot)
                                            {
                                                natives::set_door_open(g, h, slot, false, false);
                                            }
                                        }
                                    }
                                }
                                PanelRowAction::ShutAllDoors => {
                                    if let Ok(h) = v.handle() {
                                        natives::set_all_doors_shut(g, h, false);
                                    }
                                }
                                PanelRowAction::Window(win) => {
                                    let d = natives::snapshot_vehicle(g, &v);
                                    let op = if d.window_intact[win.index()] {
                                        MechanicOp::RemoveWindow(win)
                                    } else {
                                        MechanicOp::InstallWindow(win)
                                    };
                                    closed |= self.run_op(g, m, &v, op);
                                }
                                PanelRowAction::RollDownAll => {
                                    if let Ok(h) = v.handle() {
                                        for win in WindowSlot::ALL {
                                            natives::roll_down_window(g, h, win);
                                        }
                                    }
                                }
                                PanelRowAction::RollUpAll => {
                                    if let Ok(h) = v.handle() {
                                        for win in WindowSlot::ALL {
                                            natives::roll_up_window(g, h, win);
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Wheels & Tires
                    (PAGE_WHEELS, r @ 0..=3) => {
                        if let (Some(slot), Some(v)) =
                            (WheelSlot::from_index(r), self.target_vehicle(g))
                        {
                            let d = natives::snapshot_vehicle(g, &v);
                            let op = if d.tyre_burst[r] {
                                MechanicOp::MountTyre(slot)
                            } else {
                                MechanicOp::RemoveTyre(slot)
                            };
                            closed |= self.run_op(g, m, &v, op);
                        }
                    }
                    (PAGE_WHEELS, 4) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::MountAllTyres);
                        }
                    }

                    // Performance, Custom Parts & Paint
                    (PAGE_CUSTOM, 1) => m.push(self.build_custom_slots_page(g)),
                    (PAGE_CUSTOM, 2) => m.push(self.build_respray_page()),
                    (PAGE_CUSTOM, 3) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::WashVehicle);
                        }
                    }
                    (PAGE_CUSTOM, 4) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::RepairBody);
                        }
                    }
                    (PAGE_CUSTOM, 5) => {
                        if let Some(v) = self.target_vehicle(g) {
                            closed |= self.run_op(g, m, &v, MechanicOp::FullOverhaul);
                        }
                    }
                    (PAGE_CUSTOM_SLOTS, r) => {
                        let picked_slot = self
                            .state
                            .borrow()
                            .listed_custom_slots
                            .get(r)
                            .map(|e| e.0);
                        if let Some(slot_id) = picked_slot {
                            self.state.borrow_mut().selected_custom_slot = slot_id;
                            m.push(self.build_custom_items_page(g));
                        }
                    }
                    (PAGE_CUSTOM_ITEMS, r) => {
                        let picked = self.state.borrow().listed_custom_items.get(r).copied();
                        if let (Some((hash, installed)), Some(v)) = (picked, self.target_vehicle(g))
                        {
                            closed |= self.run_op(
                                g,
                                m,
                                &v,
                                MechanicOp::ToggleCustomItem {
                                    hash,
                                    install: !installed,
                                },
                            );
                        }
                    }
                    (PAGE_RESPRAY, r) => {
                        if r < RESPRAY_PRESETS.len() {
                            if let Some(v) = self.target_vehicle(g) {
                                closed |=
                                    self.run_op(g, m, &v, MechanicOp::ApplyRespray(r as u8));
                            }
                        }
                    }

                    // Work Orders (dynamic row map)
                    (PAGE_WORK_ORDERS, r) => {
                        let act = self.state.borrow().work_order_actions.get(r).copied();
                        match act {
                            Some(WorkOrderRowAction::Waypoint) => {
                                let vh = self.state.borrow().work_order.as_ref().map(|w| w.veh);
                                if let Some(v) = vh.and_then(|h| g.vehicle_from_handle(h)) {
                                    if let Ok(pos) = v.position() {
                                        let _ = g.set_waypoint(pos);
                                        let _ =
                                            g.notify("Mechanic: Waypoint set to customer vehicle.");
                                    }
                                }
                            }
                            Some(WorkOrderRowAction::Abandon) => {
                                let mut st = self.state.borrow_mut();
                                if let Some(wo) = st.work_order.take() {
                                    if let Some(b) = wo.blip {
                                        let _ = g.remove_blip(b);
                                    }
                                }
                                drop(st);
                                let _ = g.notify("Mechanic: Customer Work Order abandoned.");
                            }
                            Some(WorkOrderRowAction::Start(tier)) => {
                                let _ = start_work_order(g, &self.state, tier);
                                m.close();
                                closed = true;
                            }
                            _ => {}
                        }
                    }

                    // Settings cycle rows
                    (PAGE_SETTINGS, 0) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.work_duration_ms = next_duration_step(st.cfg.work_duration_ms);
                        st.cfg = st.cfg.clamped();
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 1) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.prompt_radius_m = next_radius_step(st.cfg.prompt_radius_m);
                        st.cfg = st.cfg.clamped();
                        st.save_settings(g);
                    }
                    _ => {}
                }
                if !closed {
                    self.refresh_current_page(g, m);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// =================================================================================================
// Registration Entry Point
// =================================================================================================

fn load_initial_config(m: &mut Mod) -> MechanicConfig {
    let dur = m
        .setting_u64(KEY_WORK_DURATION_MS)
        .map(|v| v as u32)
        .unwrap_or(WORK_DURATION_DEFAULT_MS);
    let rad = m
        .setting(KEY_PROMPT_RADIUS_M)
        .and_then(|s| s.trim().parse::<f32>().ok())
        .unwrap_or(PROMPT_RADIUS_DEFAULT_M);
    MechanicConfig {
        enabled: m.setting_bool(KEY_ENABLED).unwrap_or(true),
        work_duration_ms: dur,
        prompt_radius_m: rad,
        paid_parts: m.setting_bool(KEY_PAID_PARTS).unwrap_or(false),
        auto_open_hood: m.setting_bool(KEY_AUTO_OPEN_HOOD).unwrap_or(true),
        drop_removed_panels: m.setting_bool(KEY_DROP_PANELS).unwrap_or(false),
        play_animations: m.setting_bool(KEY_PLAY_ANIMS).unwrap_or(false),
    }
    .clamped()
}

fn register(m: &mut Mod) {
    m.author("VIper").description(
        "Interactive walk-around GTA VI mechanic: detach & bolt on individual doors/hood/trunk/tires/windows, rebuild engines, swap custom parts & tunes, and complete paid Customer Work Orders",
    );

    let cfg = load_initial_config(m);
    let state = Rc::new(RefCell::new(ModState::new(cfg)));

    // Startup heartbeat timer (350 ms) for walk-around prompts, timed jobs & Work Orders.
    {
        let st_start = state.clone();
        m.on_start(move |g| {
            st_start.borrow_mut().load_career_once(g);
            let st_tick = st_start.clone();
            let id = g.every(HEARTBEAT_MS, move |g2| mechanic_heartbeat(g2, &st_tick));
            st_start.borrow_mut().heartbeat = Some(id);
            viper::log!(
                "interactive-mechanic v{} ready (walk_around={} duration={}ms radius={:.1}m paid={} wheel_crouch={})",
                MOD_VERSION,
                st_start.borrow().cfg.enabled,
                st_start.borrow().cfg.work_duration_ms,
                st_start.borrow().cfg.prompt_radius_m,
                st_start.borrow().cfg.paid_parts,
                st_start.borrow().cfg.play_animations
            );
            Ok(())
        });
    }

    // Clean hot-reload unload: stop tasks, remove blips, withdraw prompts, cancel timer.
    {
        let st_unload = state.clone();
        m.on_unload(move |g| {
            {
                let mut st = st_unload.borrow_mut();
                if let Some(id) = st.heartbeat.take() {
                    g.cancel(id);
                }
                cancel_active_job(g, &mut st, None);
                withdraw_all_prompts(g, &mut st);
                if let Some(wo) = st.work_order.take() {
                    if let Some(b) = wo.blip {
                        let _ = g.remove_blip(b);
                    }
                }
            }
            natives::clear_mechanic_tasks(g);
            viper::log!("interactive-mechanic: unloaded cleanly");
            Ok(())
        });
    }

    // Standardized auto-assigned Mod Menu (`F5`-`F12` in Key Bindings, `L3 + R3` on controller).
    m.mod_menu(MechanicMenu {
        state: state.clone(),
    });

    // Single non-conflicting walk-around context prompt: `[E]` / `D-Pad Right`
    // (never touches X/Square Jump/Reload or LB/L1 Weapon Wheel).
    {
        let st_p = state.clone();
        m.button_prompt(
            ButtonPrompt::new(PROMPT_PRIMARY, PadButton::Right, Key::E).priority(45),
            move |g| {
                let picked = st_p
                    .borrow()
                    .proximity
                    .as_ref()
                    .map(|p| (p.veh, p.prompts.primary_op));
                if let Some((veh_h, op)) = picked {
                    if let Some(veh) = g.vehicle_from_handle(veh_h) {
                        let _ = begin_mechanic_op(g, &st_p, &veh, op)?;
                    }
                }
                Ok(())
            },
        );
    }

    // Optional unbound hotkeys for players who want direct bindings.
    {
        let st_t = state.clone();
        m.action("toggle_mechanic_mode", Key::None, move |g| {
            let on = {
                let mut st = st_t.borrow_mut();
                st.cfg.enabled = !st.cfg.enabled;
                if !st.cfg.enabled {
                    withdraw_all_prompts(g, &mut st);
                }
                st.save_settings(g);
                st.cfg.enabled
            };
            g.notify(&format!(
                "Interactive Mechanic Walk-Around: {}",
                if on { "ON" } else { "OFF" }
            ))
        });
    }

    {
        let st_i = state.clone();
        m.action("inspect_nearest_vehicle", Key::None, move |g| {
            let rad = st_i.borrow().cfg.prompt_radius_m;
            let Some(v) = find_target_vehicle(g, rad + 4.5) else {
                return g.notify("Interactive Mechanic: No vehicle nearby to inspect.");
            };
            let name = vehicle_display_name(g, &st_i, &v);
            let d = natives::snapshot_vehicle(g, &v);
            g.notify(&format!(
                "{name}: {}% Overall | Eng {}% | Body {}% | Missing Panels: {} | Flat Tires: {} | Dirt: {}%",
                d.overall_condition_pct(),
                d.engine_pct(),
                d.body_pct(),
                d.broken_door_count(),
                d.burst_tyre_count(),
                d.dirt_pct()
            ))
        });
    }

    {
        let st_u = state.clone();
        m.action("clear_mechanic_tasks", Key::None, move |g| {
            {
                let mut st = st_u.borrow_mut();
                cancel_active_job(g, &mut st, None);
                withdraw_all_prompts(g, &mut st);
            }
            natives::clear_mechanic_tasks(g);
            g.notify("Interactive Mechanic: Active job cleared & ped tasks reset.")
        });
    }

    // Console commands for diagnostics & quick jobs.
    {
        let st_cmd = state.clone();
        m.command(
            "mechanic_status",
            "Show Interactive Mechanic config, active job, and Career Stats",
            move |g, _args| {
                let st = st_cmd.borrow();
                let msg = format!(
                    "Interactive Mechanic v{}: enabled={} dur={}ms rad={:.1}m paid={} | Rank: {} (jobs={} installed={} removed={} earned=${})",
                    MOD_VERSION,
                    st.cfg.enabled,
                    st.cfg.work_duration_ms,
                    st.cfg.prompt_radius_m,
                    st.cfg.paid_parts,
                    st.career.rank_title(),
                    st.career.jobs_completed,
                    st.career.parts_installed,
                    st.career.parts_removed,
                    st.career.total_earned
                );
                let _ = g.notify(&msg);
                Ok(Args(vec![Value::Str(msg)]))
            },
        );
    }

    {
        let st_cmd = state.clone();
        m.command(
            "mechanic_inspect",
            "Print live diagnostics for the nearest vehicle",
            move |g, _args| {
                let rad = st_cmd.borrow().cfg.prompt_radius_m;
                let Some(v) = find_target_vehicle(g, rad + 4.5) else {
                    return Ok(Args(vec![Value::Str(String::from("No vehicle nearby"))]));
                };
                let name = vehicle_display_name(g, &st_cmd, &v);
                let d = natives::snapshot_vehicle(g, &v);
                let msg = format!(
                    "{name}: overall={}% eng={}% body={}% petrol={}% dirt={}% broken_doors={} flat_tyres={} broken_windows={}",
                    d.overall_condition_pct(),
                    d.engine_pct(),
                    d.body_pct(),
                    d.petrol_pct(),
                    d.dirt_pct(),
                    d.broken_door_count(),
                    d.burst_tyre_count(),
                    d.broken_window_count()
                );
                let _ = g.notify(&msg);
                Ok(Args(vec![Value::Str(msg)]))
            },
        );
    }

    {
        let st_cmd = state.clone();
        m.command(
            "mechanic_job",
            "Start a Customer Work Order (quick / collision / full)",
            move |g, args| {
                let tier = match args.0.first() {
                    Some(Value::Str(s)) if s.eq_ignore_ascii_case("full") => {
                        JobTier::FullRestoration
                    }
                    Some(Value::Str(s)) if s.eq_ignore_ascii_case("collision") => {
                        JobTier::CollisionRepair
                    }
                    _ => JobTier::QuickService,
                };
                start_work_order(g, &st_cmd, tier)?;
                Ok(Args(vec![Value::Str(tier.name().to_string())]))
            },
        );
    }

    {
        let st_cmd = state.clone();
        m.command(
            "mechanic_unstuck",
            "Cancel active mechanic job, withdraw prompts, and clear ped tasks",
            move |g, _args| {
                {
                    let mut st = st_cmd.borrow_mut();
                    cancel_active_job(g, &mut st, None);
                    withdraw_all_prompts(g, &mut st);
                }
                natives::clear_mechanic_tasks(g);
                let msg = String::from("Interactive Mechanic: cleared active job, prompts & tasks");
                let _ = g.notify(&msg);
                Ok(Args(vec![Value::Str(msg)]))
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_matches_ui_defaults() {
        let c = MechanicConfig::default();
        assert!(c.enabled);
        assert_eq!(c.work_duration_ms, 2_500);
        assert!((c.prompt_radius_m - 2.6).abs() < 1e-5);
        assert!(!c.paid_parts);
        assert!(c.auto_open_hood);
        assert!(!c.drop_removed_panels);
        assert!(!c.play_animations);
    }

    #[test]
    fn duration_and_radius_step_cyclers_wrap_cleanly() {
        assert_eq!(next_duration_step(2500), 3500);
        assert_eq!(next_duration_step(7500), 500);
        assert!((next_radius_step(2.6) - 3.0).abs() < 1e-4);
        assert!((next_radius_step(4.8) - 1.6).abs() < 1e-4);
    }
}
