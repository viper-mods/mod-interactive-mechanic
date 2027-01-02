//! Interactive Mechanic (`viper_interactive_mechanic` v0.1.1-beta.5):
//! Hands-on FiveM-inspired vehicle mechanic mod for GTA VI `1.0.2.1`.
//!
//! Park any vehicle (right outside any of Leonida's 32 Pay 'n' Spray & Auto Shops or anywhere),
//! step out on foot, and lift the hood (`[E]` / `D-Pad Right` at the front hood, or pop the hood
//! via VIper Trainer / any mod) to activate **Hood-Up Auto-Mechanic Mode** automatically!
//! Detach doors, hood, trunk, or tires right into your hands (holding real verified GTA VI 3D car
//! part props!), or open **Choose Part for Current Bone** to pick specific replacement panels,
//! ECU/Turbo stages, respray colors, and live native GTA VI custom items — carry the physical part
//! in your hands and walk up to the matching car bone to bolt it on! Persistent per-vehicle
//! detached-part tracking guarantees removed parts can ALWAYS be reinstalled even after closing &
//! reopening the hood. Close the hood or enter any vehicle to finish cleanly with zero prop leaks
//! and zero background native calls while driving or spawning vehicles.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod carry;
mod core_logic;
mod natives;
mod preview;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use viper::button_prompt::ButtonPrompt;
use viper::menu::{Event, Menu, MenuHandler, Page, Row};
use viper::{
    Args, Blip, BlipType, Door, Error, Flow, Game, Item, Key, Mod, Model, PadButton, Result,
    ScriptHandle, Subtitle, TaskId, Value, Vec3, Vehicle,
};

use crate::core_logic::{
    active_garage, bounded_crouch_ms, carry_part_label, carry_spec_for_op,
    evaluate_vehicle_mechanic_gate, format_distance_m, EdgeLatch, MenuEdge, MenuWatch, format_progress_bar,
    garages_sorted_by_distance, group_custom_slots, is_standing_at_front_hood, nearest_garage,
    prompts_for_zone, resolve_closest_zone, should_clear_tasks_on_cancel,
    vehicle_ready_for_mechanic, CareerStats, DetachedParts, DoorSlot, DutyGate,
    JobTier, MechanicConfig, MechanicOp, Pt3, SurgicalRestorePlan, TuneStage, VehicleDiagnostics,
    VehiclePartZone, WheelSlot, WindowSlot, WorkOrderProgress, ZoneHit, ZonePrompts,
    GARAGE_AUTO_OFF_DUTY_RADIUS_M, HOOD_OPEN_THRESHOLD, MAX_WORK_VEHICLE_SPEED_MPS,
    MECHANIC_GARAGES, PROMPT_RADIUS_DEFAULT_M, RESPRAY_PRESETS, TUNE_STAGES,
    WORK_DURATION_DEFAULT_MS,
};

#[cfg(not(test))]
viper::register!(register);

const MOD_VERSION: &str = env!("CARGO_PKG_VERSION");

// Persistent `[mod]` settings keys (synced with `viper_interactive_mechanic.ui.html`).
const KEY_CARRY_PROPS: &str = "carry_props";
const KEY_HOOD_AUTO_MODE: &str = "hood_auto_mode";
const KEY_GARAGE_ONLY: &str = "garage_only";
const KEY_SHOW_GARAGE_BLIPS: &str = "show_garage_blips";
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

// Single proven, conflict-free context button prompt (`[E]` / `D-Pad Right`):
// - Closed hood: `Pop Hood (Start Mechanic Work)`
// - Open hood / On Duty at ANY car bone: opens Bone Part Picker directly for that bone!
// - Carrying a 3D prop: `Fit <Part>` at matching bone, or `Drop / Set Down <Part>` away from car!
const PROMPT_PRIMARY: &str = "mechanic_interact";
/// Lightweight heartbeat interval (ms); avoids per-frame native spam.
const HEARTBEAT_MS: u64 = 350;
/// Cooldown (ms) after closing our menu before `[E]` / `D-Pad Right` can open it again (zero bounce!).
const MENU_REOPEN_COOLDOWN_MS: u64 = 1_000;
/// Nearest-garage blip refresh cadence (ms).
const GARAGE_BLIP_REFRESH_MS: u64 = 3_000;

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
const PAGE_GARAGES: u32 = 11;
const PAGE_BONE_PICKER: u32 = 12;
const PAGE_ALL_CUSTOM_ITEMS: u32 = 13;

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

/// Cached live proximity target for `[E]` / `D-Pad Right` & `[G]` / `D-Pad Left` context prompts.
struct ProximityTarget {
    veh: ScriptHandle,
    zone: Option<VehiclePartZone>,
    prompts: ZonePrompts,
}

/// Active physical car part being carried in the player's hands (FiveM `jim-mechanic` style).
struct CarriedPart {
    carrier: ScriptHandle,
    last_pos: Vec3,
    target_veh: ScriptHandle,
    target_zone: VehiclePartZone,
    /// `Some(op)` = can be fitted/bolted onto `target_veh` when walking up to `target_zone`.
    fit_op: Option<MechanicOp>,
    /// True when carrying a part just detached from the car (walk away > 2.8m to set down,
    /// or walk back to the car to re-mount!).
    is_removed_scrap: bool,
    label: String,
    visual: carry::Visual,
    anim_started: bool,
    subtitle: Option<Subtitle>,
}

/// What pressing `[E]` / `D-Pad Right` should do while carrying a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CarryPromptAction {
    FitAtBone,
    SetDownScrap,
}

#[derive(Clone, Copy, Debug)]
enum MainRowAction {
    DropCarried,
    ToggleDuty,
    BonePicker,
    Garages,
    Diagnostics,
    Engine,
    Panels,
    Wheels,
    Custom,
    WorkOrders,
    Settings,
    EmergencyReset,
}

#[derive(Clone, Copy, Debug)]
enum BonePickerAction {
    Op(MechanicOp),
    OpenCustomSlots,
    OpenAllCustomItems,
    OpenRespray,
    OpenPanels,
    OpenWheels,
    OpenMainMenu,
    None,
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
    /// FiveM-style Mechanic Duty status — ALWAYS starts `false` (Off Duty) on startup!
    on_duty: bool,
    /// Nearest-garage map blip `(garage_idx, Blip)` when `cfg.show_garage_blips` is enabled.
    garage_blip: Option<(usize, Blip)>,
    last_blip_check_ms: u64,
    /// Last timestamp (ms) when `me.vehicle().is_some()` — enforces 1s settle grace on exit.
    last_in_vehicle_ms: u64,
    /// `(veh_handle, first_seen_ms)` — ensures brand-new spawned cars settle >= 1s before any native runs.
    seen_vehicle: Option<(ScriptHandle, u64)>,
    /// Last vehicle handle for which we showed the "Hood Up — Mechanic Mode Active!" toast.
    hood_notified_veh: Option<ScriptHandle>,
    /// Last Mechanic Garage index for which we showed the one-time arrival hint toast.
    last_announced_garage: Option<usize>,
    /// Persistent per-vehicle detached parts map (NEVER cleared on hood close/reopen or Off Duty;
    /// evicted only when the vehicle handle no longer exists in the world!).
    detached_by_veh: Vec<(ScriptHandle, DetachedParts)>,
    /// Active carried car-part prop in the player's hands (if any).
    carried: Option<CarriedPart>,
    /// Action bound to `[E]` / `D-Pad Right` while `carried` is `Some`.
    carry_prompt_action: Option<CarryPromptAction>,
    /// Lazily probed GTA VI carry anim dict/clip (`DOES_ANIM_DICT_EXIST`).
    carry_anim_probed: bool,
    carry_anim_dict_clip: Option<(u32, u32)>,
    career: CareerStats,
    career_loaded: bool,
    heartbeat: Option<TaskId>,
    carry_tick: Option<TaskId>,
    active_job: Option<ActiveJob>,
    proximity: Option<ProximityTarget>,
    work_order: Option<ActiveWorkOrder>,
    pending_spawn: Option<PendingOrderSpawn>,
    /// Selected vehicle customisation slot for `PAGE_CUSTOM_ITEMS`.
    selected_custom_slot: u32,
    /// When set by pressing `[G]` / `D-Pad Left` at a car bone, `MechanicMenu::open` jumps straight
    /// into `PAGE_BONE_PICKER` for that exact bone without extra menu clicks.
    open_to_bone: Option<VehiclePartZone>,
    /// Last bone zone shown in `PAGE_BONE_PICKER` so refreshes stay locked to the chosen bone.
    active_picker_zone: Option<VehiclePartZone>,
    /// Timestamp (ms) when our menu last closed — enforces `MENU_REOPEN_COOLDOWN_MS` anti-bounce guard.
    last_menu_close_ms: u64,
    /// Last seen player position to detect teleports (> 35m jump) and auto-drop carried props cleanly.
    last_player_pos: Option<Pt3>,
    /// ANY VIper menu (this mod's or another mod's, e.g. the Trainer) open/closed across heartbeats:
    /// the mod stays fully passive while one is up and for `ANY_MENU_SETTLE_MS` after it closes.
    menu_watch: MenuWatch,
    /// Transition-only diagnostics (VIper log) for occupancy and our world prompt.
    diag_in_vehicle: EdgeLatch,
    diag_prompt: EdgeLatch,
    /// Dynamic row maps for menu dispatch.
    main_actions: Vec<MainRowAction>,
    bone_picker_actions: Vec<BonePickerAction>,
    panel_actions: Vec<PanelRowAction>,
    work_order_actions: Vec<WorkOrderRowAction>,
    listed_custom_items: Vec<(u32, bool)>,
    listed_all_custom_items: Vec<(u32, u32, bool)>,
    listed_custom_slots: Vec<(u32, usize, usize)>,
    sorted_garages: Vec<usize>,
    /// Rolling counter to diversify spawned Customer Work Order models.
    job_seed: usize,
    /// Cached `(model_hash, display_name)` to avoid rescanning the full vehicle catalog repeatedly.
    cached_model_name: Option<(u64, String)>,
}

impl ModState {
    fn new(cfg: MechanicConfig) -> Self {
        Self {
            cfg: cfg.clamped(),
            on_duty: false,
            garage_blip: None,
            last_blip_check_ms: 0,
            last_in_vehicle_ms: 0,
            seen_vehicle: None,
            hood_notified_veh: None,
            last_announced_garage: None,
            detached_by_veh: Vec::new(),
            carried: None,
            carry_prompt_action: None,
            carry_anim_probed: false,
            carry_anim_dict_clip: None,
            career: CareerStats::default(),
            career_loaded: false,
            heartbeat: None,
            carry_tick: None,
            active_job: None,
            proximity: None,
            work_order: None,
            pending_spawn: None,
            selected_custom_slot: 0,
            open_to_bone: None,
            active_picker_zone: None,
            last_menu_close_ms: 0,
            last_player_pos: None,
            menu_watch: MenuWatch::default(),
            diag_in_vehicle: EdgeLatch::default(),
            diag_prompt: EdgeLatch::default(),
            main_actions: Vec::new(),
            bone_picker_actions: Vec::new(),
            panel_actions: Vec::new(),
            work_order_actions: Vec::new(),
            listed_custom_items: Vec::new(),
            listed_all_custom_items: Vec::new(),
            listed_custom_slots: Vec::new(),
            sorted_garages: Vec::new(),
            job_seed: 0,
            cached_model_name: None,
        }
    }

    fn tracked_for(&self, h: ScriptHandle) -> Option<DetachedParts> {
        self.detached_by_veh
            .iter()
            .find(|(vh, _)| *vh == h)
            .map(|(_, d)| *d)
    }

    fn tracked_mut(&mut self, h: ScriptHandle) -> &mut DetachedParts {
        if let Some(pos) = self.detached_by_veh.iter().position(|(vh, _)| *vh == h) {
            return &mut self.detached_by_veh[pos].1;
        }
        if self.detached_by_veh.len() >= 32 {
            self.detached_by_veh.remove(0);
        }
        self.detached_by_veh.push((h, DetachedParts::default()));
        &mut self.detached_by_veh.last_mut().unwrap().1
    }

    fn prune_dead_detached(&mut self, g: &Game<'_>) {
        self.detached_by_veh
            .retain(|(vh, d)| !d.is_empty() && g.vehicle_from_handle(*vh).is_some());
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
        let _ = s.set(KEY_CARRY_PROPS, self.cfg.carry_props);
        let _ = s.set(KEY_HOOD_AUTO_MODE, self.cfg.hood_auto_mode);
        let _ = s.set(KEY_GARAGE_ONLY, self.cfg.garage_only);
        let _ = s.set(KEY_SHOW_GARAGE_BLIPS, self.cfg.show_garage_blips);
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
// Garage Blip, Duty & Teleport Helpers
// =================================================================================================

fn remove_garage_blip(g: &Game<'_>, st: &mut ModState) {
    if let Some((_, b)) = st.garage_blip.take() {
        let _ = g.remove_blip(b);
    }
}

/// Keeps a single lightweight map blip pointing to the nearest of Leonida's 32 Mechanic Garages
/// (refreshed at most once every 3 seconds; touches ZERO vehicles or controls).
fn refresh_nearest_garage_blip(g: &Game<'_>, state: &Rc<RefCell<ModState>>, player_pos: Pt3, now: u64) {
    let (show, last, cur_idx) = {
        let st = state.borrow();
        (
            st.cfg.show_garage_blips,
            st.last_blip_check_ms,
            st.garage_blip.as_ref().map(|(i, _)| *i),
        )
    };
    if !show {
        if cur_idx.is_some() {
            remove_garage_blip(g, &mut state.borrow_mut());
        }
        return;
    }
    if cur_idx.is_some() && now.saturating_sub(last) < GARAGE_BLIP_REFRESH_MS {
        return;
    }
    state.borrow_mut().last_blip_check_ms = now;

    let (idx, gar, _) = nearest_garage(player_pos);
    if cur_idx == Some(idx) {
        return;
    }
    {
        let mut st = state.borrow_mut();
        remove_garage_blip(g, &mut st);
    }
    if let Ok(b) = g.add_blip(BlipType::CAR, Vec3::new(gar.x, gar.y, gar.z)) {
        let _ = g.set_blip_style(b, BlipType::GREEN, true);
        state.borrow_mut().garage_blip = Some((idx, b));
    }
}

fn player_in_vehicle(g: &Game<'_>) -> bool {
    g.player()
        .ok()
        .is_some_and(|p| p.vehicle().ok().flatten().is_some())
}

/// Fast read-only check: is this vehicle's hood (door 4) open (`> 0.15`) or detached/broken?
/// Merges persistent tracked detached hood state so closing/reopening NEVER loses it.
fn hood_is_open_or_missing(g: &Game<'_>, state: &Rc<RefCell<ModState>>, veh: &Vehicle<'_>) -> bool {
    if veh.door_open_ratio(Door::Hood).unwrap_or(0.0) > HOOD_OPEN_THRESHOLD {
        return true;
    }
    let Ok(h) = veh.handle() else {
        return false;
    };
    if state
        .borrow()
        .tracked_for(h)
        .is_some_and(|t| t.doors[DoorSlot::Hood.index()])
    {
        return true;
    }
    natives::is_door_broken(g, h, DoorSlot::Hood)
}

/// Captures live vehicle diagnostics merged with persistent `detached_by_veh` state so previously
/// detached doors, hood, trunk, tires, and windows ALWAYS show `Install New ...` even after
/// closing and reopening the hood!
fn snapshot_tracked(
    g: &Game<'_>,
    state: &Rc<RefCell<ModState>>,
    veh: &Vehicle<'_>,
) -> VehicleDiagnostics {
    let tracked = veh
        .handle()
        .ok()
        .and_then(|h| state.borrow().tracked_for(h));
    natives::snapshot_vehicle_with_tracked(g, veh, tracked.as_ref())
}

// =================================================================================================
// Physical Prop Carry-to-Fit System (FiveM jim-mechanic / jg-mechanic Style)
// =================================================================================================

/// Detaches & deletes any active carried prop, stops ONLY the secondary carry anim (safe even when
/// seated in a vehicle!), and clears carry HUD state.
fn clear_carried_part(g: &Game<'_>, st: &mut ModState, reason: &str, notice: Option<&str>) {
    st.carry_prompt_action = None;
    let dict_clip = st.carry_anim_dict_clip;
    if let Some(mut c) = st.carried.take() {
        if let Some(sub) = c.subtitle {
            g.remove_subtitle(sub);
        }
        c.visual.clear(g, reason);
        if c.anim_started {
            natives::stop_carry_anim(g, dict_clip);
        }
        if let Some(msg) = notice {
            let _ = g.notify(msg);
        }
    }
}

// The SDK schedules every(0) on the next available game hook. Keep model
// polling, target searches, animation and UI updates on the slow heartbeat.
fn carry_frame(g: &Game<'_>, st: &mut ModState) {
    let Some(c) = st.carried.as_mut() else { return };
    let Ok(me) = g.player() else {
        clear_carried_part(g, st, "player unavailable", None);
        return;
    };
    let reason = if !me.is_alive() {
        "death"
    } else if !matches!(me.vehicle(), Ok(None)) {
        "vehicle entry"
    } else if me.entity().handle().ok() != Some(c.carrier) {
        "player changed"
    } else {
        let Ok(pos) = me.position() else { return };
        if pos.distance(c.last_pos) <= 35.0 {
            c.last_pos = pos;
            if let Ok(heading) = me.heading() {
                c.visual.frame(g, c.carrier, pos, heading);
            }
            return;
        }
        "teleport"
    };
    clear_carried_part(g, st, reason, None);
}

/// Puts a real 3D GTA VI car-part prop into the player's hands so they walk up to the matching
/// vehicle bone and press `[E] / D-Pad Right` to bolt it on (or carry a removed part away).
fn start_carrying_part(
    g: &Game<'_>,
    state: &Rc<RefCell<ModState>>,
    veh: &Vehicle<'_>,
    op: MechanicOp,
    is_removed_scrap: bool,
) -> Result<()> {
    let veh_h = veh.handle()?;
    let (prop_spec, target_zone) = carry_spec_for_op(op);
    let fit_op = if is_removed_scrap { removed_part_fit(op) } else { Some(op) };
    let label = carry_part_label(op);
    let now = g.now_ms();

    // Optional carry animation ONLY when user explicitly opted into `play_animations` (OFF by default
    // so carrying 3D car-part props NEVER touches ped locomotion or traps walking controls!).
    let play_anims = state.borrow().cfg.play_animations;
    let anim_dc = if play_anims {
        let probed = state.borrow().carry_anim_probed;
        if !probed {
            let found = natives::probe_carry_anim(g);
            let mut st = state.borrow_mut();
            st.carry_anim_probed = true;
            st.carry_anim_dict_clip = found;
            found
        } else {
            state.borrow().carry_anim_dict_clip
        }
    } else {
        None
    };

    {
        let mut st = state.borrow_mut();
        clear_carried_part(g, &mut st, "replaced", None);
        withdraw_all_prompts(g, &mut st);
    }

    let me = g.player()?;
    let mut carried = CarriedPart {
        carrier: me.entity().handle()?,
        last_pos: me.position()?,
        target_veh: veh_h,
        target_zone,
        fit_op,
        is_removed_scrap,
        label: label.clone(),
        visual: carry::Visual::request(prop_spec, now),
        anim_started: false,
        subtitle: None,
    };

    carried.visual.stream(g, now);
    if play_anims {
        if let Some((dh, ch)) = anim_dc {
            if natives::try_play_carry_anim(g, dh, ch) {
                carried.anim_started = true;
            }
        }
    }

    let msg = if is_removed_scrap {
        format!(
            "Holding removed {label} — walk away & press [E] to Drop, or to {} to Re-Mount!",
            target_zone.label()
        )
    } else {
        format!(
            "Carrying {label} — walk to {} & press [E] / D-Pad Right to fit! (Walk away to Drop)",
            target_zone.label()
        )
    };
    carried.subtitle = g.subtitle(&msg, 900).ok();
    let _ = g.notify(&msg);

    state.borrow_mut().carried = Some(carried);
    Ok(())
}

/// Computes world position of a target vehicle zone for carry-to-fit proximity.
fn zone_world_anchor(g: &Game<'_>, veh: &Vehicle<'_>, zone: VehiclePartZone) -> Option<Pt3> {
    let v_pos = to_pt3(veh.position().ok()?);
    let [r, f, u] = veh.basis().ok()?;
    let basis = [to_pt3(r), to_pt3(f), to_pt3(u)];
    let local = match zone {
        VehiclePartZone::EngineBay => (0.0, 2.0, 0.35),
        VehiclePartZone::Door(s) => s.local_fallback(),
        VehiclePartZone::Wheel(w) => w.local_fallback(),
        VehiclePartZone::Exhaust => (0.0, -2.2, 0.15),
        VehiclePartZone::BodyExterior => (0.0, 0.0, 0.3),
    };
    let [right, fwd, up] = basis;
    let fallback = v_pos
        .add(right.scale(local.0))
        .add(fwd.scale(local.1))
        .add(up.scale(local.2));
    if matches!(zone, VehiclePartZone::BodyExterior) {
        return Some(v_pos);
    }
    let h = veh.handle().ok()?;
    let bone_opt = match zone {
        VehiclePartZone::EngineBay => natives::bone_world_pos(g, h, "engine"),
        VehiclePartZone::Wheel(w) => natives::bone_world_pos(g, h, w.bone_name()),
        VehiclePartZone::Exhaust => natives::bone_world_pos(g, h, "exhaust"),
        VehiclePartZone::Door(_) | VehiclePartZone::BodyExterior => None,
    };
    Some(
        bone_opt
            .filter(|p| p.is_nonzero() && p.dist(v_pos) <= crate::core_logic::MAX_TRUSTED_BONE_OFFSET_M)
            .unwrap_or(fallback),
    )
}

/// Checks whether mechanic work (`op`) on `veh` is permitted right now:
/// - Opening/closing the hood itself is always allowed (respecting `garage_only` if enabled),
///   because popping the hood IS how you activate Hood-Up Auto-Mechanic Mode!
/// - All other work is allowed when `on_duty` OR (`hood_auto_mode` && hood is open/missing),
///   respecting `garage_only` if enabled.
fn ensure_vehicle_work_allowed(
    g: &Game<'_>,
    state: &Rc<RefCell<ModState>>,
    veh: &Vehicle<'_>,
    op: MechanicOp,
) -> bool {
    let Ok(me) = g.player() else {
        return false;
    };
    let Ok(pos) = me.position() else {
        return false;
    };
    let p3 = to_pt3(pos);
    let (on_duty, hood_auto_mode, garage_only) = {
        let st = state.borrow();
        (st.on_duty, st.cfg.hood_auto_mode, st.cfg.garage_only)
    };
    let is_hood_toggle = matches!(
        op,
        MechanicOp::OpenDoor(DoorSlot::Hood) | MechanicOp::CloseDoor(DoorSlot::Hood)
    );
    let hood_ready = is_hood_toggle || (hood_auto_mode && hood_is_open_or_missing(g, state, veh));
    match evaluate_vehicle_mechanic_gate(
        on_duty || is_hood_toggle,
        hood_auto_mode,
        garage_only,
        hood_ready,
        p3,
    ) {
        DutyGate::Allowed => true,
        DutyGate::OffDuty => {
            if hood_auto_mode {
                let _ = g.notify(
                    "Interactive Mechanic: Pop the car's hood first ([E]/D-Pad Right at front hood) or Clock On Duty!",
                );
            } else {
                let _ = g.notify(
                    "Interactive Mechanic: Clock On Duty (or enable Hood-Up Mode in Settings) first!",
                );
            }
            false
        }
        DutyGate::OutsideGarage {
            nearest_idx,
            nearest_name,
            dist_m,
        } => {
            let gar = MECHANIC_GARAGES[nearest_idx];
            let _ = g.set_waypoint(Vec3::new(gar.x, gar.y, gar.z));
            let _ = g.notify(&format!(
                "Mechanic (Garage Only): Head to {nearest_name} ({}) or disable Garage Only Mode in Settings.",
                format_distance_m(dist_m)
            ));
            false
        }
    }
}

/// Checks whether starting a Customer Work Order is allowed right now (respects `garage_only`).
fn ensure_work_order_allowed(g: &Game<'_>, state: &Rc<RefCell<ModState>>) -> bool {
    let Ok(me) = g.player() else {
        return false;
    };
    let Ok(pos) = me.position() else {
        return false;
    };
    let p3 = to_pt3(pos);
    let garage_only = state.borrow().cfg.garage_only;
    if garage_only && active_garage(p3).is_none() {
        let (_, gar, dist) = nearest_garage(p3);
        let _ = g.set_waypoint(Vec3::new(gar.x, gar.y, gar.z));
        let _ = g.notify(&format!(
            "Mechanic (Garage Only): Drive/teleport to {} ({}) to accept shop Work Orders!",
            gar.name,
            format_distance_m(dist)
        ));
        return false;
    }
    true
}

/// Clocks the player On Duty (validating Garage Only Mode) or Off Duty (cleaning all state).
fn toggle_mechanic_duty(g: &Game<'_>, state: &Rc<RefCell<ModState>>) -> bool {
    let currently_on = state.borrow().on_duty;
    if currently_on {
        let in_car = player_in_vehicle(g);
        let mut st = state.borrow_mut();
        st.on_duty = false;
        st.seen_vehicle = None;
        clear_carried_part(g, &mut st, "off duty", None);
        cancel_active_job(g, &mut st, None, in_car);
        withdraw_all_prompts(g, &mut st);
        drop(st);
        let _ = g.notify("Interactive Mechanic: Clocked OFF DUTY.");
        return false;
    }

    let Ok(me) = g.player() else {
        return false;
    };
    let Ok(pos) = me.position() else {
        return false;
    };
    let p3 = to_pt3(pos);
    let garage_only = state.borrow().cfg.garage_only;

    if garage_only {
        if let Some((_, gar, _)) = active_garage(p3) {
            state.borrow_mut().on_duty = true;
            let _ = g.notify(&format!(
                "Interactive Mechanic: ON DUTY at {}! Step out next to a parked car to work.",
                gar.name
            ));
            return true;
        }
        let (_, gar, dist) = nearest_garage(p3);
        let _ = g.set_waypoint(Vec3::new(gar.x, gar.y, gar.z));
        let _ = g.notify(&format!(
            "Mechanic (Garage Only): Drive/teleport to {} ({}) to clock On Duty! GPS waypoint set.",
            gar.name,
            format_distance_m(dist)
        ));
        return false;
    }

    state.borrow_mut().on_duty = true;
    let _ = g.notify("Interactive Mechanic: ON DUTY (Roadside / Work Anywhere mode)!");
    true
}

/// Safely teleports the player (and their vehicle if driving) to garage `idx`.
fn teleport_to_garage(g: &Game<'_>, state: &Rc<RefCell<ModState>>, idx: usize) {
    let Some(gar) = MECHANIC_GARAGES.get(idx) else {
        return;
    };
    let dest = Vec3::new(gar.x, gar.y, gar.z + 0.5);
    let Ok(me) = g.player() else {
        return;
    };
    let in_car = me.vehicle().ok().flatten();
    {
        let mut st = state.borrow_mut();
        st.seen_vehicle = None;
        clear_carried_part(g, &mut st, "garage teleport", None);
        withdraw_all_prompts(g, &mut st);
        cancel_active_job(g, &mut st, None, in_car.is_some());
    }
    if let Some(veh) = in_car {
        let _ = veh.set_position(dest);
    } else {
        let _ = me.teleport(dest);
    }
    let _ = g.notify(&format!(
        "Arrived at {} — open menu to Clock On Duty!",
        gar.name
    ));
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

/// Map a removal to its inverse without starting a second carry on refit.
fn removed_part_fit(op: MechanicOp) -> Option<MechanicOp> {
    match op {
        MechanicOp::DetachDoor(slot) => Some(MechanicOp::InstallDoor(slot)),
        MechanicOp::RemoveTyre(slot) => Some(MechanicOp::MountTyre(slot)),
        MechanicOp::RemoveWindow(slot) => Some(MechanicOp::InstallWindow(slot)),
        MechanicOp::ToggleCustomItem { hash, install: false } => {
            Some(MechanicOp::ToggleCustomItem { hash, install: true })
        }
        _ => None,
    }
}

// The game rebuilds fragments asynchronously. Recheck both handle and pool
// generation before restoring unrelated damage on the rebuilt vehicle.
fn rebuild_parts(g: &Game<'_>, veh: &Vehicle<'_>, h: ScriptHandle, plan: SurgicalRestorePlan) {
    let generation = veh.entity().slot();
    natives::set_vehicle_fixed(g, veh);
    g.after(140, move |g| {
        if let Some(v) = g.vehicle_from_handle(h).filter(|v| v.entity().slot() == generation) {
            natives::apply_surgical_restore(g, &v, &plan);
        }
        Ok(())
    });
}

fn mount_wheels(
    g: &Game<'_>,
    veh: &Vehicle<'_>,
    h: ScriptHandle,
    before: &VehicleDiagnostics,
    slot: Option<WheelSlot>,
) {
    if let Some(slot) = slot {
        let _ = veh.fix_tyre(natives::wheel_to_sdk(slot));
    } else {
        natives::fix_all_tyres(veh);
    }
    let Some(plan) = SurgicalRestorePlan::for_wheels(before, slot) else { return };
    let generation = veh.entity().slot();
    let removed = before.wheels_removed;
    // Give the targeted repair a tick first. Some vehicles require the
    // fragment to be rebuilt separately. Leave ordinary punctures alone.
    g.after(100, move |g| {
        let Some(v) = g.vehicle_from_handle(h).filter(|v| v.entity().slot() == generation) else {
            return Ok(());
        };
        let rebuild = WheelSlot::ALL.into_iter().any(|w| {
            removed[w.index()] && !plan.keep_wheels_removed[w.index()]
                && natives::wheel_fragment(g, h, w) != Some(false)
        });
        viper::log!("wheel: mount {slot:?} rebuild={rebuild} keep={:?}", plan.keep_wheels_removed);
        if rebuild {
            rebuild_parts(g, &v, h, plan.clone());
        }
        Ok(())
    });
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
    let before = snapshot_tracked(g, state, &veh);

    match op {
        MechanicOp::OpenDoor(slot) => {
            natives::set_door_open(g, h, slot, false, false);
            if slot == DoorSlot::Hood && cfg.hood_auto_mode {
                let mut st = state.borrow_mut();
                st.hood_notified_veh = Some(h);
                drop(st);
                let _ = g.notify(
                    "Hood open — Mechanic Mode ACTIVE! Walk to any car part & press [E] / D-Pad Right to Choose / Swap Parts!",
                );
            }
        }
        MechanicOp::CloseDoor(slot) => {
            natives::set_door_shut(g, h, slot, false);
            if slot == DoorSlot::Hood {
                let was_off_duty = {
                    let mut st = state.borrow_mut();
                    st.hood_notified_veh = None;
                    if !st.on_duty {
                        withdraw_all_prompts(g, &mut st);
                        true
                    } else {
                        false
                    }
                };
                if was_off_duty {
                    let _ = g.notify("Hood closed — Mechanic Mode finished.");
                }
            }
        }
        MechanicOp::DetachDoor(slot) => {
            natives::set_door_broken(g, h, slot, !cfg.drop_removed_panels);
            {
                let mut st = state.borrow_mut();
                st.tracked_mut(h).mark_door_detached(slot);
                st.career.parts_removed = st.career.parts_removed.saturating_add(1);
                st.save_career(g);
            }
        }
        MechanicOp::InstallDoor(slot) => {
            let plan = SurgicalRestorePlan::for_single_door_install(&before, slot);
            rebuild_parts(g, &veh, h, plan);
            let mut st = state.borrow_mut();
            st.tracked_mut(h).mark_door_installed(slot);
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::RemoveTyre(slot) => {
            let Some(bone) = natives::detach_wheel(g, h, slot) else {
                viper::log!("wheel: no detachable bone for {slot:?}");
                let _ = g.notify("This wheel cannot be removed.");
                return Ok(());
            };
            let generation = veh.entity().slot();
            viper::log!("wheel: detach {slot:?} bone={bone} vehicle={h:?} slot={generation:#x}");
            let pending = state.clone();
            g.after(160, move |g| {
                let Some(v) = g.vehicle_from_handle(h).filter(|v| v.entity().slot() == generation) else {
                    return Ok(());
                };
                let broken = natives::wheel_broken(g, h, bone);
                viper::log!("wheel: check {slot:?} bone={bone} broken={broken:?}");
                if broken != Some(true) {
                    let _ = g.notify("Wheel separation could not be confirmed.");
                    return Ok(());
                }
                {
                    let mut st = pending.borrow_mut();
                    st.tracked_mut(h).mark_tyre_removed(slot);
                    st.career.parts_removed = st.career.parts_removed.saturating_add(1);
                    st.save_career(g);
                }
                finish_op(g, &pending, &v, op, charged)
            });
            return Ok(());
        }
        MechanicOp::MountTyre(slot) => {
            mount_wheels(g, &veh, h, &before, Some(slot));
            let mut st = state.borrow_mut();
            st.tracked_mut(h).mark_tyre_mounted(slot);
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::MountAllTyres => {
            mount_wheels(g, &veh, h, &before, None);
            let mut st = state.borrow_mut();
            st.tracked_mut(h).mark_all_tyres_mounted();
            st.career.parts_installed = st.career.parts_installed.saturating_add(4);
            st.save_career(g);
        }
        MechanicOp::SetBulletproofTyres(on) => {
            let _ = veh.set_tyres_can_burst(!on);
            if on {
                mount_wheels(g, &veh, h, &before, None);
                let mut st = state.borrow_mut();
                st.tracked_mut(h).mark_all_tyres_mounted();
                st.career.parts_installed = st.career.parts_installed.saturating_add(1);
                st.save_career(g);
            }
        }
        MechanicOp::RemoveWindow(slot) => {
            natives::remove_window(g, h, slot);
            let mut st = state.borrow_mut();
            st.tracked_mut(h).mark_window_removed(slot);
            st.career.parts_removed = st.career.parts_removed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::InstallWindow(slot) => {
            let plan = SurgicalRestorePlan::for_single_window_install(&before, slot);
            rebuild_parts(g, &veh, h, plan);
            let mut st = state.borrow_mut();
            st.tracked_mut(h).mark_window_installed(slot);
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
        MechanicOp::InstallForgedBlock => {
            natives::install_forged_engine_block(g, h);
            viper::log!("interactive-mechanic: installed Forged Engine Block (fireproof + no degrade)");
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::InstallNitrousKit => {
            natives::install_nitrous_kit(g, h);
            viper::log!("interactive-mechanic: installed Nitrous Oxide (N2O) Kit (100% fill)");
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::SetDriftTyres(drift) => {
            natives::set_drift_tyres(g, h, drift);
            viper::log!("interactive-mechanic: set drift tire compound reduce_grip={drift}");
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::InstallReinforcedSuspension => {
            natives::install_reinforced_suspension(g, h);
            viper::log!("interactive-mechanic: installed Forged Reinforced Suspension & Hubs");
            let mut st = state.borrow_mut();
            st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            st.save_career(g);
        }
        MechanicOp::InstallPerformanceExhaust => {
            natives::install_performance_exhaust(g, h, &veh);
            viper::log!("interactive-mechanic: installed Performance Exhaust (+25% top speed)");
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
            st.tracked_mut(h).clear_all();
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
            // Verified GTA VI 1.0.2.1 natives: SET_VEHICLE_MOD_KIT(0) +
            // _ADD_MOD_ITEM_TO_VEHICLE (0xF8D9720AB9633C40, 3 args) /
            // _REMOVE_MOD_ITEM_FROM_VEHICLE (0xBAF45734DD937C4E, 2 args).
            let before_inst = natives::is_mod_installed(g, h, hash)
                || veh.has_custom_item(hash).unwrap_or(false);
            let ok = if install {
                natives::add_mod_item(g, h, hash)
            } else {
                natives::remove_mod_item(g, h, hash)
            };
            let after_inst = natives::is_mod_installed(g, h, hash)
                || veh.has_custom_item(hash).unwrap_or(false);
            viper::log!(
                "interactive-mechanic: custom_item {hash:#010X} install={install} native_ok={ok} installed: {before_inst} -> {after_inst}"
            );
            if !install && (!ok || !before_inst || after_inst) {
                viper::log!("carry: skipped unconfirmed custom item removal {hash:#010X}");
                return Err(Error::Refused("custom item removal"));
            }
            let mut st = state.borrow_mut();
            if install {
                st.career.parts_installed = st.career.parts_installed.saturating_add(1);
            } else {
                st.career.parts_removed = st.career.parts_removed.saturating_add(1);
            }
            st.save_career(g);
        }
    }

    finish_op(g, state, &veh, op, charged)
}

fn finish_op(
    g: &Game<'_>,
    state: &Rc<RefCell<ModState>>,
    veh: &Vehicle<'_>,
    op: MechanicOp,
    charged: u32,
) -> Result<()> {
    let cfg = state.borrow().cfg;
    if removed_part_fit(op).is_some() {
        let on_foot = !player_in_vehicle(g);
        let dropped = matches!(op, MechanicOp::DetachDoor(_)) && cfg.drop_removed_panels;
        viper::log!("carry: part removed {op:?} enabled={} dropped={dropped} on_foot={on_foot}", cfg.carry_props);
        if cfg.carry_props && !dropped && on_foot {
            if let Err(e) = start_carrying_part(g, state, veh, op, true) {
                viper::log!("carry: start failed {e:?}");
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
    g.after(320, move |g2| {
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
    if !ensure_vehicle_work_allowed(g, state, veh, op) {
        return Ok(false);
    }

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
                | MechanicOp::InstallForgedBlock
                | MechanicOp::InstallNitrousKit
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

fn cancel_active_job(
    g: &Game<'_>,
    st: &mut ModState,
    reason: Option<&str>,
    player_in_vehicle: bool,
) {
    if let Some(job) = st.active_job.take() {
        if let Some(sub) = job.subtitle {
            g.remove_subtitle(sub);
        }
        // CRITICAL: NEVER call CLEAR_PED_TASKS when the player entered or spawned into a vehicle!
        if should_clear_tasks_on_cancel(job.playing_anim, player_in_vehicle) {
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
    if !ensure_work_order_allowed(g, state) {
        return Ok(());
    }
    // Automatically clock On Duty when accepting a Customer Work Order so the player can
    // immediately walk up and repair the customer vehicle without extra menu clicks.
    state.borrow_mut().on_duty = true;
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
            state.borrow_mut().tracked_mut(h).mark_door_detached(door);
        }
    }
    for &wheel in tier.tyres_to_burst() {
        let _ = veh.burst_tyre(natives::wheel_to_sdk(wheel), true, 1000.0);
        state.borrow_mut().tracked_mut(h).mark_tyre_removed(wheel);
    }
    for &win in tier.windows_to_remove() {
        natives::remove_window(g, h, win);
        state.borrow_mut().tracked_mut(h).mark_window_removed(win);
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

    let diag = snapshot_tracked(g, state, &veh);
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
    let flow = mechanic_heartbeat_inner(g, state);
    // Transition-only diagnostic: is our single `[E]` / `D-Pad Right` world prompt up?
    let mut st = state.borrow_mut();
    let shown = st.proximity.is_some() || st.carry_prompt_action.is_some();
    if let Some(now_shown) = st.diag_prompt.observe(shown) {
        viper::log!(
            "interactive-mechanic: world prompt {} (on_duty={} carrying={} job={})",
            if now_shown { "shown" } else { "withdrawn" },
            st.on_duty,
            st.carried.is_some(),
            st.active_job.is_some()
        );
    }
    flow
}

fn mechanic_heartbeat_inner(g: &Game<'_>, state: &Rc<RefCell<ModState>>) -> Result<Flow> {
    {
        let mut st = state.borrow_mut();
        st.load_career_once(g);
    }

    let now = g.now_ms();
    let Ok(me) = g.player() else {
        return Ok(Flow::Continue);
    };
    let Ok(p_vec) = me.position() else {
        return Ok(Flow::Continue);
    };
    let player_pos = to_pt3(p_vec);

    // 0a. ANY VIper menu (ours or another mod's — e.g. Trainer > Vehicles > Spawn) open/close
    // edges. While one is up and for `ANY_MENU_SETTLE_MS` after it closes, the mod is fully
    // passive: no prompt, no vehicle natives, and the new-vehicle settle timer restarts, so a car
    // spawned (and the player warped into it) from a menu is never touched mid-spawn and our
    // prompt never competes with the menu host while it hands the controls back to the game.
    let menu_blocking = viper::host::any_menu_blocking();
    let menu_scan_ok = {
        let mut st = state.borrow_mut();
        match st.menu_watch.observe(menu_blocking, now) {
            Some(MenuEdge::Opened) => {
                viper::log!("interactive-mechanic: a VIper menu opened — mechanic passive");
                if st.proximity.is_some() {
                    withdraw_all_prompts(g, &mut st);
                }
            }
            Some(MenuEdge::Closed) => {
                viper::log!(
                    "interactive-mechanic: VIper menus closed — staying passive {} ms (in_vehicle={})",
                    crate::core_logic::ANY_MENU_SETTLE_MS,
                    me.vehicle().ok().flatten().is_some()
                );
                st.seen_vehicle = None;
                st.hood_notified_veh = None;
            }
            None => {}
        }
        st.menu_watch.world_scan_allowed(now)
    };

    // 0. Keep single nearest-garage blip updated lazily (ZERO vehicle natives or control touches).
    refresh_nearest_garage_blip(g, state, player_pos, now);

    // 0b. One-time friendly arrival toast whenever entering any of the 32 Leonida Mechanic Garages.
    if let Some((idx, gar, _)) = active_garage(player_pos) {
        let should_announce = {
            let mut st = state.borrow_mut();
            if st.last_announced_garage != Some(idx) {
                st.last_announced_garage = Some(idx);
                true
            } else {
                false
            }
        };
        if should_announce {
            let _ = g.notify(&format!(
                "{} — park right outside the bay (driving inside triggers vanilla Pay 'n' Spray) & press [E] / D-Pad Right at the front hood to start!",
                gar.name
            ));
        }
    } else if nearest_garage(player_pos).2 > GARAGE_AUTO_OFF_DUTY_RADIUS_M {
        state.borrow_mut().last_announced_garage = None;
    }

    // 1. INSTANT VEHICLE-ENTRY / SPAWN-INTO-VEHICLE / DEATH SAFETY GUARD:
    // Whenever the player enters OR spawns into ANY vehicle (or dies), immediately drop & delete
    // any carried prop (stopping ONLY the secondary anim, NEVER calling CLEAR_PED_TASKS on a
    // seated driver!), withdraw all prompts, and cancel any active walk-around job.
    if me.vehicle().ok().flatten().is_some() || !me.is_alive() {
        let in_car = me.vehicle().ok().flatten().is_some();
        let mut auto_off = false;
        {
            let mut st = state.borrow_mut();
            if st.diag_in_vehicle.observe(in_car) == Some(true) {
                viper::log!(
                    "interactive-mechanic: player in vehicle — mechanic passive (carrying={} job={} prompt={})",
                    st.carried.is_some(),
                    st.active_job.is_some(),
                    st.proximity.is_some()
                );
            }
            if in_car {
                st.last_in_vehicle_ms = now;
            }
            st.seen_vehicle = None;
            st.hood_notified_veh = None;
            if st.carried.is_some() {
                clear_carried_part(g, &mut st, if in_car { "vehicle entry" } else { "death" }, None);
            }
            if st.proximity.is_some() {
                withdraw_all_prompts(g, &mut st);
            }
            if st.active_job.is_some() {
                cancel_active_job(g, &mut st, None, in_car);
            }
            if st.on_duty && st.cfg.garage_only {
                let (_, _, dist) = nearest_garage(player_pos);
                if dist > GARAGE_AUTO_OFF_DUTY_RADIUS_M {
                    st.on_duty = false;
                    auto_off = true;
                }
            }
        }
        if auto_off {
            let _ = g.notify("Interactive Mechanic: Left garage — clocked OFF DUTY.");
        }
        return Ok(Flow::Continue);
    }

    if state.borrow_mut().diag_in_vehicle.observe(false) == Some(false) {
        viper::log!("interactive-mechanic: player on foot");
    }

    // 1b. Teleport watchdog: if the player jumped > 35m in one heartbeat (e.g. Trainer teleport),
    // immediately drop any carried 3D prop and withdraw prompts cleanly.
    let teleported = {
        let mut st = state.borrow_mut();
        let prev = st.last_player_pos.replace(player_pos);
        prev.is_some_and(|p| p.dist(player_pos) > 35.0)
    };
    if teleported {
        let mut st = state.borrow_mut();
        if st.carried.is_some() {
            clear_carried_part(g, &mut st, "teleport", None);
        }
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        if st.active_job.is_some() {
            cancel_active_job(g, &mut st, None, false);
        }
    }

    // Evict dead vehicle handles from persistent DetachedParts map (never clears live vehicles!).
    state.borrow_mut().prune_dead_detached(g);

    // 2. Poll pending Customer Work Order vehicle spawn across ModelStreaming.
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

    // 3. Advance active timed mechanic job (works both On Duty and in Hood-Up Mode).
    let job_done = {
        let mut st = state.borrow_mut();
        if let Some(job) = st.active_job.as_mut() {
            let moved_far = player_pos.dist(job.anchor) > 3.5;
            if moved_far || g.vehicle_from_handle(job.veh).is_none() {
                cancel_active_job(g, &mut st, Some("Mechanic: Repair cancelled."), false);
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

    // 3b. Active Physical Carry-to-Fit Loop (FiveM jim-mechanic style):
    // Streams & attaches the collision-free 3D prop and shows single `[E]` / `D-Pad Right` Fit / Drop prompt.
    let has_carried = state.borrow().carried.is_some();
    if has_carried {
        let menu_open = !menu_scan_ok;
        let (target_veh_h, target_zone, fit_op, is_scrap, label, anim_dc, anim_started, play_anims, radius) = {
            let mut st = state.borrow_mut();
            let anim_dc = st.carry_anim_dict_clip;
            let play_anims = st.cfg.play_animations;
            let radius = st.cfg.prompt_radius_m;
            if let Some(c) = st.carried.as_mut() {
                c.visual.stream(g, now);
                (
                    c.target_veh,
                    c.target_zone,
                    c.fit_op,
                    c.is_removed_scrap,
                    c.label.clone(),
                    anim_dc,
                    c.anim_started,
                    play_anims,
                    radius,
                )
            } else {
                return Ok(Flow::Continue);
            }
        };

        if play_anims && !anim_started {
            if let Some((dh, ch)) = anim_dc {
                if natives::try_play_carry_anim(g, dh, ch) {
                    if let Some(c) = state.borrow_mut().carried.as_mut() {
                        c.anim_started = true;
                    }
                }
            }
        }

        let Some(veh) = g.vehicle_from_handle(target_veh_h) else {
            let mut st = state.borrow_mut();
            clear_carried_part(g, &mut st, "vehicle gone", Some("Mechanic: Vehicle gone — dropped carried part."));
            withdraw_all_prompts(g, &mut st);
            return Ok(Flow::Continue);
        };

        let anchor = zone_world_anchor(g, &veh, target_zone)
            .or_else(|| veh.position().ok().map(to_pt3))
            .unwrap_or(player_pos);
        let veh_center = veh.position().ok().map(to_pt3).unwrap_or(anchor);
        let dist_zone = player_pos.dist(anchor);
        let dist_car = player_pos.dist(veh_center);
        let fit_reach = if matches!(target_zone, VehiclePartZone::BodyExterior) {
            radius + 2.2
        } else {
            radius + 0.9
        };

        if menu_open {
            let mut st = state.borrow_mut();
            st.carry_prompt_action = None;
            g.withdraw_prompt(PROMPT_PRIMARY);
        } else if fit_op.is_some() && dist_zone <= fit_reach {
            let verb = if is_scrap { "Re-Mount" } else { "Fit" };
            let prompt_txt = format!("{verb} {label}");
            let _ = g.offer_prompt(PROMPT_PRIMARY, &prompt_txt);
            let mut st = state.borrow_mut();
            st.carry_prompt_action = Some(CarryPromptAction::FitAtBone);
            if let Some(c) = st.carried.as_mut() {
                if let Some(old) = c.subtitle.take() {
                    g.remove_subtitle(old);
                }
                c.subtitle = g
                    .subtitle(
                        &format!("Ready! Press [E] / D-Pad Right to {verb} {label}"),
                        550,
                    )
                    .ok();
            }
        } else if dist_car >= 2.8 {
            // Walk away from the car (> 2.8m) to drop ANY carried part cleanly with `[E]` / `D-Pad Right`!
            let prompt_txt = format!("Drop / Set Down {label}");
            let _ = g.offer_prompt(PROMPT_PRIMARY, &prompt_txt);
            let mut st = state.borrow_mut();
            st.carry_prompt_action = Some(CarryPromptAction::SetDownScrap);
            if let Some(c) = st.carried.as_mut() {
                if let Some(old) = c.subtitle.take() {
                    g.remove_subtitle(old);
                }
                c.subtitle = g
                    .subtitle(
                        &format!("Press [E] / D-Pad Right to Drop {label}"),
                        550,
                    )
                    .ok();
            }
        } else {
            let mut st = state.borrow_mut();
            st.carry_prompt_action = None;
            g.withdraw_prompt(PROMPT_PRIMARY);
            if let Some(c) = st.carried.as_mut() {
                if let Some(old) = c.subtitle.take() {
                    g.remove_subtitle(old);
                }
                let guide = if is_scrap {
                    format!(
                        "Carrying {label} — walk to {} to Re-Mount, or step away (>3m) to Drop",
                        target_zone.label()
                    )
                } else {
                    format!(
                        "Carrying {label} — walk to {} ({:.1}m) to fit",
                        target_zone.label(),
                        dist_zone
                    )
                };
                c.subtitle = g.subtitle(&guide, 550).ok();
            }
        }
        return Ok(Flow::Continue);
    }

    // 4. Fast exits when prompts are disabled, busy, a menu is open, or both On-Duty & Hood-Up Mode are OFF.
    let (on_duty, hood_auto_mode, garage_only, enabled, radius, busy, last_in_veh) = {
        let st = state.borrow();
        (
            st.on_duty,
            st.cfg.hood_auto_mode,
            st.cfg.garage_only,
            st.cfg.enabled,
            st.cfg.prompt_radius_m,
            st.active_job.is_some(),
            st.last_in_vehicle_ms,
        )
    };

    // Auto clock Off Duty if the player walked far away from all garages in Garage Only Mode.
    if on_duty && garage_only && nearest_garage(player_pos).2 > GARAGE_AUTO_OFF_DUTY_RADIUS_M {
        let mut st = state.borrow_mut();
        st.on_duty = false;
        st.seen_vehicle = None;
        st.hood_notified_veh = None;
        withdraw_all_prompts(g, &mut st);
        drop(st);
        let _ = g.notify("Interactive Mechanic: Left garage — clocked OFF DUTY.");
        return Ok(Flow::Continue);
    }

    if !enabled
        || busy
        || !menu_scan_ok
        || now.saturating_sub(state.borrow().last_menu_close_ms) < MENU_REOPEN_COOLDOWN_MS
        || (!on_duty && !hood_auto_mode)
        || (garage_only && active_garage(player_pos).is_none())
    {
        let mut st = state.borrow_mut();
        if (!on_duty && !hood_auto_mode) || !menu_scan_ok {
            // Restart the 1.0 s new-vehicle settle once menus are gone (Trainer spawns!).
            st.seen_vehicle = None;
        }
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        return Ok(Flow::Continue);
    }

    // 5. Find closest vehicle within range and enforce strict 1.0s settle + stationary guard!
    let search_r = if on_duty { radius + 3.5 } else { 4.5_f32.max(radius + 1.5) };
    let Ok(veh) = g.nearest_vehicle(search_r) else {
        let mut st = state.borrow_mut();
        st.seen_vehicle = None;
        st.hood_notified_veh = None;
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        return Ok(Flow::Continue);
    };

    let speed = veh.speed().unwrap_or(99.0);
    let Ok(veh_h) = veh.handle() else {
        return Ok(Flow::Continue);
    };

    // Track first-seen timestamp per vehicle handle so brand-new spawned cars settle >= 1.0s
    // before we ever invoke even a single read-only hood native.
    let first_seen = {
        let mut st = state.borrow_mut();
        match st.seen_vehicle {
            Some((prev_h, t0)) if prev_h == veh_h => Some(t0),
            _ => {
                st.seen_vehicle = Some((veh_h, now));
                Some(now)
            }
        }
    };

    if !vehicle_ready_for_mechanic(false, now, last_in_veh, first_seen, speed) {
        let mut st = state.borrow_mut();
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
        return Ok(Flow::Continue);
    }

    // 6. Decide whether Full Walk-Around Mechanic Mode is active for this vehicle:
    // - Always active when On Duty; OR
    // - Automatically active when `hood_auto_mode` is ON and this car's hood is open/detached!
    let hood_up = if on_duty {
        true
    } else {
        hood_is_open_or_missing(g, state, &veh)
    };

    if on_duty || (hood_auto_mode && hood_up) {
        // Notify once when Hood-Up Auto-Mechanic Mode activates on a vehicle (e.g. hood popped via Trainer).
        if !on_duty && hood_auto_mode {
            let should_toast = {
                let mut st = state.borrow_mut();
                if st.hood_notified_veh != Some(veh_h) {
                    st.hood_notified_veh = Some(veh_h);
                    true
                } else {
                    false
                }
            };
            if should_toast {
                let _ = g.notify(
                    "Mechanic Mode Active (Hood Up)! Walk to any car part & press [E] / D-Pad Right to Choose / Swap Parts!",
                );
            }
        }

        let diag = snapshot_tracked(g, state, &veh);
        let Some(hit) = resolve_vehicle_zone(g, &veh, &diag, radius) else {
            let mut st = state.borrow_mut();
            if st.proximity.is_some() {
                withdraw_all_prompts(g, &mut st);
            }
            return Ok(Flow::Continue);
        };

        let prompts = prompts_for_zone(hit.zone, &diag);
        // Single clean prompt: pressing `[E]` / `D-Pad Right` at ANY bone opens the Bone Part Picker
        // directly for that bone (quick detach/install is Row 0, plus all custom/performance parts)!
        let bone_prompt = format!("Work on {} (Choose Parts)", hit.zone.label());
        let _ = g.offer_prompt(PROMPT_PRIMARY, &bone_prompt);
        state.borrow_mut().proximity = Some(ProximityTarget {
            veh: veh_h,
            zone: Some(hit.zone),
            prompts,
        });
        return Ok(Flow::Continue);
    }

    // 7. Hood is CLOSED & Off Duty (with `hood_auto_mode == true`):
    // ZERO full snapshots and ZERO 12-bone sweeps! Only pure local-space front-hood proximity check.
    // Walking past the side doors shows ZERO prompts; standing right in front of the hood offers
    // `[E] / D-Pad Right: Pop Hood (Start Mechanic Work)`.
    state.borrow_mut().hood_notified_veh = None;
    let at_hood = veh
        .position()
        .ok()
        .zip(veh.basis().ok())
        .is_some_and(|(vp, [r, f, u])| {
            is_standing_at_front_hood(
                player_pos,
                to_pt3(vp),
                [to_pt3(r), to_pt3(f), to_pt3(u)],
                radius,
            )
        });

    if at_hood && natives::does_door_exist(g, veh_h, DoorSlot::Hood) {
        let label = String::from("Pop Hood (Start Mechanic Work)");
        let _ = g.offer_prompt(PROMPT_PRIMARY, &label);
        state.borrow_mut().proximity = Some(ProximityTarget {
            veh: veh_h,
            zone: None,
            prompts: ZonePrompts {
                primary_label: label,
                primary_op: MechanicOp::OpenDoor(DoorSlot::Hood),
                secondary_label: None,
                secondary_op: None,
            },
        });
    } else {
        let mut st = state.borrow_mut();
        if st.proximity.is_some() {
            withdraw_all_prompts(g, &mut st);
        }
    }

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

    /// Runs `op` on `veh`:
    /// - When `carry_props` is ON, player is on foot, and `op` is an install/upgrade/paint/wash
    ///   part chosen from the menu: puts the verified 3D part prop into the player's hands and
    ///   closes the menu so they walk up to the matching car bone and press `[E] / D-Pad Right`!
    /// - Otherwise runs `begin_mechanic_op` directly (closing menu immediately on timed jobs).
    fn run_op(&self, g: &Game<'_>, m: &mut Menu, veh: &Vehicle<'_>, op: MechanicOp) -> bool {
        let carry_install = self.state.borrow().cfg.carry_props
            && !op.is_instant()
            && !matches!(
                op,
                MechanicOp::DetachDoor(_)
                    | MechanicOp::RemoveTyre(_)
                    | MechanicOp::RemoveWindow(_)
                    | MechanicOp::ToggleCustomItem { install: false, .. }
            )
            && !player_in_vehicle(g);

        if carry_install {
            if !ensure_vehicle_work_allowed(g, &self.state, veh, op) {
                return false;
            }
            if start_carrying_part(g, &self.state, veh, op, false).is_ok() {
                {
                let mut st = self.state.borrow_mut();
                st.last_menu_close_ms = g.now_ms();
                st.menu_watch.note_closed(g.now_ms());
            }
                m.close();
                return true;
            }
        }

        if matches!(begin_mechanic_op(g, &self.state, veh, op), Ok(true)) {
            {
                let mut st = self.state.borrow_mut();
                st.last_menu_close_ms = g.now_ms();
                st.menu_watch.note_closed(g.now_ms());
            }
            m.close();
            true
        } else {
            false
        }
    }

    fn build_main_page(&self, g: &Game<'_>) -> Page {
        let (on_duty, hood_auto_mode, garage_only, prompt_radius_m, paid_parts, career, wo_veh, carried_lbl) = {
            let st = self.state.borrow();
            (
                st.on_duty,
                st.cfg.hood_auto_mode,
                st.cfg.garage_only,
                st.cfg.prompt_radius_m,
                st.cfg.paid_parts,
                st.career,
                st.work_order.as_ref().map(|w| w.veh),
                st.carried.as_ref().map(|c| c.label.clone()),
            )
        };
        let player_pos = g
            .player()
            .ok()
            .and_then(|p| p.position().ok())
            .map(to_pt3)
            .unwrap_or_default();
        let (_, near_gar, near_dist) = nearest_garage(player_pos);
        let in_garage = active_garage(player_pos);

        // Allow inspecting a nearby vehicle whenever On Duty OR when Hood-Up Mode is active on it!
        let target = self.target_vehicle(g);
        let target_hood_open = target
            .as_ref()
            .is_some_and(|v| hood_is_open_or_missing(g, &self.state, v));
        let mechanic_active = on_duty || (hood_auto_mode && target_hood_open);

        let (duty_label, duty_detail, duty_desc) = if on_duty {
            let where_txt = in_garage
                .map(|(_, gar, _)| gar.name)
                .unwrap_or("Roadside");
            (
                String::from("Clock OFF Duty (Stop Mechanic Mode)"),
                String::from("ON DUTY"),
                format!(
                    "Currently ON DUTY ({where_txt}). Select to clock Off Duty (Hood-Up Mode still works whenever you pop a car's hood!)."
                ),
            )
        } else if hood_auto_mode && target_hood_open {
            (
                String::from("Clock ON Duty (Full Shift Mode)"),
                String::from("HOOD UP"),
                String::from(
                    "Hood-Up Mechanic Mode is ACTIVE on the nearby car! Walk around & press [E]/D-Pad Right on parts, or close the hood to finish.",
                ),
            )
        } else if let Some((_, gar, _)) = in_garage {
            (
                format!("Clock ON Duty at {}", gar.name),
                String::from("IN GARAGE"),
                String::from(
                    "Inside a Mechanic Garage! Pop any car's hood ([E]/D-Pad Right at front hood) OR select here to clock On Duty.",
                ),
            )
        } else if garage_only {
            (
                String::from("Clock ON Duty (Drive to Garage First)"),
                String::from("OFF DUTY"),
                format!(
                    "Garage Only Mode is ON. Nearest shop: {} ({}). Select to set GPS waypoint or use Mechanic Garages & Teleport below!",
                    near_gar.name,
                    format_distance_m(near_dist)
                ),
            )
        } else {
            (
                String::from("Clock ON Duty (Or Pop Any Hood!)"),
                String::from("READY"),
                String::from(
                    "Walk to any parked car's front hood & press [E]/D-Pad Right to Pop Hood & start working — or select here to clock On Duty!",
                ),
            )
        };

        let mut current_zone_txt = String::from("Nearby");
        let (veh_detail, veh_desc) = if !mechanic_active && target.is_none() {
            (
                String::from("No Car"),
                String::from("Park near a car & lift its hood ([E]/D-Pad Right at front hood) to start Mechanic Mode."),
            )
        } else if let Some(ref v) = target {
            if mechanic_active {
                let name = vehicle_display_name(g, &self.state, v);
                let diag = snapshot_tracked(g, &self.state, v);
                let zone_txt = resolve_vehicle_zone(g, v, &diag, prompt_radius_m)
                    .map(|z| z.zone.label())
                    .unwrap_or("Nearby");
                current_zone_txt = String::from(zone_txt);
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
                let name = vehicle_display_name(g, &self.state, v);
                (
                    String::from("Pop Hood"),
                    format!(
                        "{name} nearby — pop the hood ([E]/D-Pad Right at front hood, via Trainer, or Engine Bay below) to start Mechanic Mode!"
                    ),
                )
            }
        } else {
            (
                String::from("No Vehicle"),
                String::from("Walk near a parked vehicle (or start a Customer Work Order) to inspect and wrench on it."),
            )
        };

        let wo_detail = if let Some(veh_h) = wo_veh {
            if let Some(v) = g.vehicle_from_handle(veh_h) {
                let p = WorkOrderProgress::evaluate(&snapshot_tracked(g, &self.state, &v));
                format!("Active ({}/{})", p.done_items, p.total_items)
            } else {
                String::from("Active")
            }
        } else {
            format!("{} jobs", career.jobs_completed)
        };

        let mut rows = Vec::new();
        let mut actions = Vec::new();

        if let Some(ref lbl) = carried_lbl {
            rows.push(
                Row::action(format!("Drop Carried Part ({lbl})"))
                    .detail("Drop")
                    .description("Puts down the car part you are currently carrying in your hands."),
            );
            actions.push(MainRowAction::DropCarried);
        }

        rows.push(
            Row::action(duty_label)
                .detail(duty_detail)
                .description(duty_desc),
        );
        actions.push(MainRowAction::ToggleDuty);

        rows.push(
            Row::submenu("Choose Part for Current Bone")
                .detail(if target.is_some() {
                    current_zone_txt.clone()
                } else {
                    String::from("No Car")
                })
                .description(
                    "Pick specific replacement panels, ECU/Turbo stages, tires, native custom parts, or paint right for the bone you're standing at — carry the 3D prop in your hands and walk up to fit it!",
                ),
        );
        actions.push(MainRowAction::BonePicker);

        rows.push(
            Row::submenu("Mechanic Garages (32 Shops) & Teleport")
                .detail(format_distance_m(near_dist))
                .description(format!(
                    "Nearest: {} ({}). Teleport right to any of Leonida's 32 verified Pay 'n' Spray & Auto Shops (brings your car!).",
                    near_gar.name,
                    format_distance_m(near_dist)
                )),
        );
        actions.push(MainRowAction::Garages);

        rows.push(
            Row::submenu("Live Diagnostics & Inspection")
                .detail(veh_detail)
                .description(veh_desc),
        );
        actions.push(MainRowAction::Diagnostics);

        rows.push(
            Row::submenu("Engine Bay & Powertrain")
                .detail(if target.is_some() {
                    "Hood / Engine / ECU"
                } else if on_duty {
                    "No Car"
                } else {
                    "Pop Hood"
                })
                .description(
                    "Pop/detach/install hood, rebuild smoking engines & fuel tanks, toggle ignition, and choose specific ECU/Turbo tunes.",
                ),
        );
        actions.push(MainRowAction::Engine);

        rows.push(
            Row::submenu("Body Panels & Glass")
                .detail("Doors / Hood / Trunk")
                .description(
                    "Physically detach individual doors, hood, or trunk into your hands and carry/bolt on brand-new replacement panels or windows.",
                ),
        );
        actions.push(MainRowAction::Panels);

        rows.push(
            Row::submenu("Wheels & Tires")
                .detail("FL / FR / RL / RR")
                .description(
                    "Unbolt tires into your hands, carry & mount fresh tires one-by-one, or fit Bulletproof Kevlar tires.",
                ),
        );
        actions.push(MainRowAction::Wheels);

        rows.push(
            Row::submenu("Performance, Custom Parts & Paint")
                .detail("Mods / Paint / Wash")
                .description(
                    "Choose live native GTA VI vehicle custom parts by slot, pick shop respray colors, wash & detail, or run a Full Overhaul.",
                ),
        );
        actions.push(MainRowAction::Custom);

        rows.push(
            Row::submenu("Customer Work Orders & Career")
                .detail(wo_detail)
                .description(format!(
                    "Rank: {} | Parts Installed: {} | Removed: {} | Earned: ${}",
                    career.rank_title(),
                    career.parts_installed,
                    career.parts_removed,
                    career.total_earned
                )),
        );
        actions.push(MainRowAction::WorkOrders);

        rows.push(
            Row::submenu("Workshop Settings")
                .detail(if garage_only {
                    if paid_parts {
                        "Garage / Paid"
                    } else {
                        "Garage Only"
                    }
                } else {
                    "Hood-Up Mode"
                })
                .description(
                    "Toggle Carry Props in Hands, Hood-Up Auto-Mode, Garage Only Mode, garage map blip, walk-around prompts, work duration, and part pricing.",
                ),
        );
        actions.push(MainRowAction::Settings);

        rows.push(
            Row::action("Emergency Reset: Off Duty, Drop Prop & Clear Tasks")
                .detail("Unstuck")
                .description(
                    "Clocks Off Duty, drops any carried prop, cancels any active job, clears prompts, releases on-foot tasks, and closes this menu.",
                ),
        );
        actions.push(MainRowAction::EmergencyReset);

        self.state.borrow_mut().main_actions = actions;
        Page::new(
            PAGE_MAIN,
            format!("Interactive Mechanic v{MOD_VERSION}"),
            rows,
        )
    }

    fn build_bone_picker_page(&self, g: &Game<'_>, zone_override: Option<VehiclePartZone>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            self.state.borrow_mut().bone_picker_actions =
                vec![BonePickerAction::None, BonePickerAction::OpenMainMenu];
            return Page::new(
                PAGE_BONE_PICKER,
                "Choose / Swap Parts",
                vec![
                    Row::action("No vehicle nearby")
                        .description("Walk near a parked vehicle first."),
                    Row::submenu("Open Full Mechanic Workshop Menu")
                        .description("Garages, Customer Work Orders, and Workshop Settings."),
                ],
            );
        };
        let rad = self.state.borrow().cfg.prompt_radius_m;
        let d = snapshot_tracked(g, &self.state, &veh);
        let zone = zone_override
            .or_else(|| resolve_vehicle_zone(g, &veh, &d, rad + 1.5).map(|z| z.zone))
            .unwrap_or(VehiclePartZone::EngineBay);
        self.state.borrow_mut().active_picker_zone = Some(zone);

        let vname = vehicle_display_name(g, &self.state, &veh);
        if let Ok(h) = veh.handle() {
            natives::ensure_mod_kit(g, h);
        }
        let raw_custom = veh.custom_items().unwrap_or_default();
        let custom_count = raw_custom.len();
        let slot_count = {
            let flat: Vec<(u32, u32, bool)> = raw_custom
                .iter()
                .map(|it| (it.hash, it.slot, it.installed))
                .collect();
            group_custom_slots(&flat).len()
        };
        viper::log!(
            "interactive-mechanic: Bone Picker opened veh='{}' zone='{}' native_custom_items={} slots={}",
            vname,
            zone.label(),
            custom_count,
            slot_count
        );

        let cur_tune = TuneStage::closest_index(d.power_pct);
        let mut rows = Vec::new();
        let mut actions = Vec::new();

        match zone {
            VehiclePartZone::EngineBay => {
                let hood = DoorSlot::Hood;
                if d.door_broken[hood.index()] {
                    rows.push(
                        Row::action("Pick Up & Fit Brand-New Hood")
                            .detail("MISSING")
                            .description("Carry a new hood panel in your hands and bolt it onto the engine bay."),
                    );
                    actions.push(BonePickerAction::Op(MechanicOp::InstallDoor(hood)));
                } else {
                    rows.push(
                        Row::action(if d.door_open[hood.index()] {
                            "Close Hood (Finish Mechanic Work)"
                        } else {
                            "Pop / Open Hood"
                        })
                        .detail(if d.door_open[hood.index()] { "Open" } else { "Closed" }),
                    );
                    actions.push(BonePickerAction::Op(if d.door_open[hood.index()] {
                        MechanicOp::CloseDoor(hood)
                    } else {
                        MechanicOp::OpenDoor(hood)
                    }));
                    rows.push(
                        Row::action("Detach / Remove Hood (Into Hands)")
                            .detail("Unbolt")
                            .description("Unbolts the hood from the car and places it into your hands."),
                    );
                    actions.push(BonePickerAction::Op(MechanicOp::DetachDoor(hood)));
                }

                rows.push(
                    Row::action("Carry & Fit: Rebuild Engine & Oil Service")
                        .detail(format!("{}%", d.engine_pct()))
                        .description("Carry fresh engine block parts to the engine bay to restore engine & fuel health to 100%."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::ServiceEngine));

                rows.push(
                    Row::action("Carry & Fit: Forged Engine Block (Fireproof / No Wear)")
                        .detail("Upgrade")
                        .description("Carries a forged engine block to the bay: restores 100% engine health, disables engine fires, and stops engine degradation."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::InstallForgedBlock));

                rows.push(
                    Row::action("Carry & Fit: Nitrous Oxide (N2O) Bottle Kit")
                        .detail("100% N2O")
                        .description("Installs and fills a full Nitrous Oxide bottle kit on this vehicle."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::InstallNitrousKit));

                rows.push(
                    Row::action("Carry & Fit: Patch Fuel Tank & Lines")
                        .detail(format!("{}%", d.petrol_pct())),
                );
                actions.push(BonePickerAction::Op(MechanicOp::ServicePetrolTank));

                for (i, stage) in TUNE_STAGES.iter().enumerate() {
                    rows.push(
                        Row::action(format!("Carry & Flash ECU Tune: {} ({})", stage.name, stage.detail))
                            .detail(if i == cur_tune { "ACTIVE" } else { "Fit" })
                            .marked(i == cur_tune)
                            .description("Choose this exact ECU / Turbo performance tune stage to carry & flash at the engine bay."),
                    );
                    actions.push(BonePickerAction::Op(MechanicOp::ApplyTuneStage(i as u8)));
                }
            }
            VehiclePartZone::Door(slot) => {
                if d.door_broken[slot.index()] {
                    rows.push(
                        Row::action(format!("Pick Up & Fit Brand-New {}", slot.name()))
                            .detail("MISSING")
                            .description("Carry a replacement panel in your hands and bolt it right onto this doorway."),
                    );
                    actions.push(BonePickerAction::Op(MechanicOp::InstallDoor(slot)));
                } else {
                    rows.push(
                        Row::action(format!("Detach / Remove {} (Into Hands)", slot.name()))
                            .detail("Unbolt")
                            .description("Unbolts this panel and places it in your hands."),
                    );
                    actions.push(BonePickerAction::Op(MechanicOp::DetachDoor(slot)));
                    rows.push(
                        Row::action(if d.door_open[slot.index()] {
                            format!("Close {}", slot.name())
                        } else {
                            format!("Open {}", slot.name())
                        })
                        .detail(if d.door_open[slot.index()] { "Open" } else { "Closed" }),
                    );
                    actions.push(BonePickerAction::Op(if d.door_open[slot.index()] {
                        MechanicOp::CloseDoor(slot)
                    } else {
                        MechanicOp::OpenDoor(slot)
                    }));
                }

                if let Some(win) = match slot {
                    DoorSlot::FrontLeft => Some(WindowSlot::FrontLeft),
                    DoorSlot::FrontRight => Some(WindowSlot::FrontRight),
                    DoorSlot::RearLeft => Some(WindowSlot::RearLeft),
                    DoorSlot::RearRight => Some(WindowSlot::RearRight),
                    _ => None,
                } {
                    let intact = d.window_intact[win.index()];
                    rows.push(
                        Row::action(if intact {
                            format!("Remove {}", win.name())
                        } else {
                            format!("Pick Up & Fit New {}", win.name())
                        })
                        .detail(if intact { "Intact" } else { "BROKEN" }),
                    );
                    actions.push(BonePickerAction::Op(if intact {
                        MechanicOp::RemoveWindow(win)
                    } else {
                        MechanicOp::InstallWindow(win)
                    }));
                }

                rows.push(
                    Row::action("Carry & Fit: Reinforced Chassis & Suspension Armor")
                        .detail(format!("{}% Body", d.body_pct()))
                        .description("Restores bodywork to 100% and reinforces hubs & suspension against deformation."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::InstallReinforcedSuspension));

                rows.push(
                    Row::submenu("Choose Shop Respray Paint Color")
                        .detail(format!("{} colors", RESPRAY_PRESETS.len())),
                );
                actions.push(BonePickerAction::OpenRespray);
                rows.push(Row::submenu("All Body Panels & Glass").detail("Panels"));
                actions.push(BonePickerAction::OpenPanels);
            }
            VehiclePartZone::Wheel(slot) => {
                let i = slot.index();
                if d.tyre_burst[i] {
                    rows.push(
                        Row::action(format!("Pick Up & Mount Fresh {}", slot.name()))
                            .detail(if d.wheels_removed[i] { "REMOVED" } else if d.tyre_on_rim[i] { "ON RIM" } else { "FLAT" })
                            .description("Carry a brand-new tire in your hands and bolt it onto this wheel hub."),
                    );
                    actions.push(BonePickerAction::Op(MechanicOp::MountTyre(slot)));
                } else {
                    rows.push(
                        Row::action(format!("Unbolt / Remove {} (Into Hands)", slot.name()))
                            .detail("Intact")
                            .description("Unbolts the wheel and puts it in your hands."),
                    );
                    actions.push(BonePickerAction::Op(MechanicOp::RemoveTyre(slot)));
                }

                rows.push(
                    Row::action("Pick Up & Mount All 4 Fresh Tires")
                        .detail(format!("{} flat", d.burst_tyre_count())),
                );
                actions.push(BonePickerAction::Op(MechanicOp::MountAllTyres));

                rows.push(
                    Row::action(if d.bulletproof_tyres {
                        "Swap Back to Standard Street Tires"
                    } else {
                        "Pick Up & Fit Bulletproof Kevlar Tires"
                    })
                    .detail(if d.bulletproof_tyres { "FITTED" } else { "Upgrade" }),
                );
                actions.push(BonePickerAction::Op(MechanicOp::SetBulletproofTyres(
                    !d.bulletproof_tyres,
                )));

                rows.push(
                    Row::action("Carry & Fit: Drift Slicks Compound (Low Grip)")
                        .detail("Drift")
                        .description("Installs low-traction drift tires (`SET_VEHICLE_REDUCE_GRIP(true)`) for effortless drifts."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::SetDriftTyres(true)));

                rows.push(
                    Row::action("Carry & Fit: Street Performance Grip Compound")
                        .detail("Grip")
                        .description("Restores full high-traction street grip compound (`SET_VEHICLE_REDUCE_GRIP(false)`)."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::SetDriftTyres(false)));

                rows.push(
                    Row::action("Carry & Fit: Forged Reinforced Suspension & Hubs")
                        .detail("Heavy Duty")
                        .description("Prevents wheel deformation and wheel snap-off while restoring chassis health to 100%."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::InstallReinforcedSuspension));

                rows.push(Row::submenu("All 4 Wheels & Tires").detail("Wheels"));
                actions.push(BonePickerAction::OpenWheels);
            }
            VehiclePartZone::Exhaust | VehiclePartZone::BodyExterior => {
                rows.push(
                    Row::action("Carry & Fit: Performance Exhaust & Top-Speed Kit (+25%)")
                        .detail("Upgrade")
                        .description("Carries a performance exhaust pipe to the rear and boosts top-speed & engine power."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::InstallPerformanceExhaust));

                rows.push(
                    Row::action("Carry & Fit: Nitrous Oxide (N2O) Kit")
                        .detail("100% N2O")
                        .description("Installs and fills a full Nitrous Oxide bottle kit."),
                );
                actions.push(BonePickerAction::Op(MechanicOp::InstallNitrousKit));

                rows.push(
                    Row::submenu("Choose Shop Respray Paint Color")
                        .detail(format!("{} colors", RESPRAY_PRESETS.len())),
                );
                actions.push(BonePickerAction::OpenRespray);
                rows.push(
                    Row::action("Carry Detail Kit & Wash Exterior")
                        .detail(format!("{}% Dirt", d.dirt_pct())),
                );
                actions.push(BonePickerAction::Op(MechanicOp::WashVehicle));
                rows.push(
                    Row::action("Carry Body Kit & Repair Bodywork")
                        .detail(format!("{}%", d.body_pct())),
                );
                actions.push(BonePickerAction::Op(MechanicOp::RepairBody));
                rows.push(
                    Row::action("Run Full Showroom Overhaul")
                        .detail("Restore All"),
                );
                actions.push(BonePickerAction::Op(MechanicOp::FullOverhaul));
            }
        }

        // Always expose BOTH grouped & flat Native GTA VI Custom Parts AND the Full Workshop Menu
        // on EVERY bone so the player can always choose ANY custom visual part on the car!
        rows.push(
            Row::submenu("Native Vehicle Custom Parts (By Slot)")
                .detail(format!("{custom_count} parts"))
                .description("Browse GTA VI's real native customisation parts for this vehicle grouped by slot — pick one to carry & bolt on!"),
        );
        actions.push(BonePickerAction::OpenCustomSlots);

        if custom_count > 0 {
            rows.push(
                Row::submenu("Browse ALL Native Custom Parts (Flat List)")
                    .detail(format!("{custom_count} items"))
                    .description("List every native custom part on this vehicle directly without slot submenus."),
            );
            actions.push(BonePickerAction::OpenAllCustomItems);
        }

        rows.push(
            Row::submenu("Open Full Mechanic Workshop Menu")
                .detail("Workshop")
                .description("Access Garages & Teleport, Customer Work Orders, Diagnostics, and Settings."),
        );
        actions.push(BonePickerAction::OpenMainMenu);

        self.state.borrow_mut().bone_picker_actions = actions;
        Page::new(
            PAGE_BONE_PICKER,
            format!("Parts: {}", zone.label()),
            rows,
        )
    }

    fn build_garages_page(&self, g: &Game<'_>) -> Page {
        let player_pos = g
            .player()
            .ok()
            .and_then(|p| p.position().ok())
            .map(to_pt3)
            .unwrap_or_default();
        let sorted = garages_sorted_by_distance(player_pos);
        let nearest = sorted[0];

        let mut rows = vec![
            Row::action(format!("Teleport to Nearest: {}", nearest.1.name))
                .detail(format_distance_m(nearest.2))
                .description(
                    "Teleports you (and your current vehicle if driving) straight to the closest Leonida Mechanic Garage.",
                ),
            Row::action(format!("Set GPS Waypoint: {}", nearest.1.name))
                .detail(format_distance_m(nearest.2))
                .description("Marks the nearest Pay 'n' Spray / Auto Shop on your GPS."),
        ];

        let mut indices = Vec::with_capacity(sorted.len());
        for (idx, gar, dist) in sorted {
            indices.push(idx);
            rows.push(
                Row::action(gar.name)
                    .detail(format_distance_m(dist))
                    .description("Select to teleport straight to this verified Leonida Mechanic Garage."),
            );
        }
        self.state.borrow_mut().sorted_garages = indices;
        Page::new(PAGE_GARAGES, "Leonida Mechanic Garages (32)", rows)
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
        let d = snapshot_tracked(g, &self.state, &veh);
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
        let d = snapshot_tracked(g, &self.state, &veh);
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
        let d = snapshot_tracked(g, &self.state, &veh);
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
        let d = snapshot_tracked(g, &self.state, &veh);
        let mut rows = Vec::new();

        for slot in WheelSlot::ALL {
            let i = slot.index();
            let (label, detail) = if d.tyre_burst[i] {
                (
                    format!("Mount Fresh {}", slot.name()),
                    if d.wheels_removed[i] { "REMOVED" } else if d.tyre_on_rim[i] { "ON RIM" } else { "FLAT" },
                )
            } else {
                (format!("Unbolt / Remove {}", slot.name()), "Intact")
            };
            rows.push(
                Row::action(label)
                    .detail(detail)
                    .description("Unbolt a wheel or mount a fresh replacement tire."),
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
        let d = snapshot_tracked(g, &self.state, &veh);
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
        if let Ok(h) = veh.handle() {
            natives::ensure_mod_kit(g, h);
        }
        let veh_h = veh.handle().ok();
        let items = veh.custom_items().unwrap_or_default();
        let flat: Vec<(u32, u32, bool)> = items
            .iter()
            .map(|it| {
                let inst = veh_h.is_some_and(|h| natives::is_mod_installed(g, h, it.hash))
                    || it.installed;
                (it.hash, it.slot, inst)
            })
            .collect();
        let grouped = group_custom_slots(&flat);
        self.state.borrow_mut().listed_custom_slots = grouped.clone();

        if grouped.is_empty() {
            return Page::new(
                PAGE_CUSTOM_SLOTS,
                "Vehicle Custom Parts",
                vec![Row::action("No native visual mod slots on this model")
                    .description("This vehicle model has no native appearance customisation items. Use the Bone Part Picker for Forged Engine, Nitrous, ECU Tunes, Drift Slicks, Suspension, Exhaust & Respray!")],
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
        let veh_h = veh.handle().ok();
        let items: Vec<(u32, bool)> = veh
            .custom_items()
            .unwrap_or_default()
            .into_iter()
            .filter(|it| it.slot == slot_id)
            .map(|it| {
                let inst = veh_h.is_some_and(|h| natives::is_mod_installed(g, h, it.hash))
                    || it.installed;
                (it.hash, inst)
            })
            .collect();
        self.state.borrow_mut().listed_custom_items = items.clone();

        let rows: Vec<Row> = items
            .iter()
            .enumerate()
            .map(|(i, &(hash, installed))| {
                let action_word = if installed { "Remove" } else { "Pick Up & Fit" };
                Row::action(format!("{action_word} Part #{} ({hash:#010X})", i + 1))
                    .detail(if installed { "INSTALLED" } else { "Available" })
                    .marked(installed)
                    .description(
                        "Select to carry & bolt this native GTA VI vehicle part on (or unbolt it) right outside the car.",
                    )
            })
            .collect();
        Page::new(PAGE_CUSTOM_ITEMS, format!("Slot #{slot_id} Parts"), rows)
    }

    fn build_all_custom_items_page(&self, g: &Game<'_>) -> Page {
        let Some(veh) = self.target_vehicle(g) else {
            self.state.borrow_mut().listed_all_custom_items.clear();
            return Page::new(
                PAGE_ALL_CUSTOM_ITEMS,
                "All Native Custom Parts",
                vec![Row::action("No vehicle nearby")],
            );
        };
        if let Ok(h) = veh.handle() {
            natives::ensure_mod_kit(g, h);
        }
        let veh_h = veh.handle().ok();
        let mut items: Vec<(u32, u32, bool)> = veh
            .custom_items()
            .unwrap_or_default()
            .into_iter()
            .map(|it| {
                let inst = veh_h.is_some_and(|h| natives::is_mod_installed(g, h, it.hash))
                    || it.installed;
                (it.hash, it.slot, inst)
            })
            .collect();
        items.sort_by_key(|&(h, s, _)| (s, h));
        self.state.borrow_mut().listed_all_custom_items = items.clone();

        if items.is_empty() {
            return Page::new(
                PAGE_ALL_CUSTOM_ITEMS,
                "All Native Custom Parts",
                vec![Row::action("No native custom parts on this vehicle model")],
            );
        }

        let rows: Vec<Row> = items
            .iter()
            .enumerate()
            .map(|(i, &(hash, slot, installed))| {
                let action_word = if installed { "Remove" } else { "Pick Up & Fit" };
                Row::action(format!("{action_word} Slot #{slot} Part #{} ({hash:#010X})", i + 1))
                    .detail(if installed { "INSTALLED" } else { "Available" })
                    .marked(installed)
                    .description("Select to carry & install (or remove) this native GTA VI custom part.")
            })
            .collect();
        Page::new(PAGE_ALL_CUSTOM_ITEMS, "All Native Custom Parts", rows)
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
                let diag = snapshot_tracked(g, &self.state, &v);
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
            Row::toggle("Carry Part Props in Hands", cfg.carry_props).description(
                "ON (Default): Choosing a part puts the real 3D GTA VI prop in your hands so you walk up to the car bone to fit it (and detached parts go into your hands). OFF: Installs directly.",
            ),
            Row::toggle("Hood-Up Auto-Mechanic Mode", cfg.hood_auto_mode).description(
                "ON (Default): Lifting any parked car's hood ([E]/D-Pad Right at front hood or via Trainer) automatically activates Mechanic Mode!",
            ),
            Row::toggle("Garage Only Mode (Strict Shop Bays)", cfg.garage_only).description(
                "OFF (Default): Hood-Up Mechanic Mode works anywhere. ON = Restricts repairs & hood-up work strictly to Leonida's 32 Mechanic Garages.",
            ),
            Row::toggle("Show Nearest Garage Map Blip", cfg.show_garage_blips).description(
                "Shows a green car blip on the radar/map for the closest Pay 'n' Spray / Auto Shop.",
            ),
            Row::toggle("Walk-Around Prompts ([E]/D-Pad Right)", cfg.enabled).description(
                "Shows a single non-conflicting [E] / D-Pad Right context prompt on foot near parked cars (zero activity while driving/spawning).",
            ),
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
                "ON = Detached doors/hood/trunk drop physically on the ground. OFF = Put into hands / workshop.",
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
            PAGE_BONE_PICKER => {
                let z = self.state.borrow().active_picker_zone;
                self.build_bone_picker_page(g, z)
            }
            PAGE_GARAGES => self.build_garages_page(g),
            PAGE_DIAGNOSTICS => self.build_diagnostics_page(g),
            PAGE_ENGINE => self.build_engine_page(g),
            PAGE_PANELS => self.build_panels_page(g),
            PAGE_WHEELS => self.build_wheels_page(g),
            PAGE_CUSTOM => self.build_custom_page(g),
            PAGE_CUSTOM_SLOTS => self.build_custom_slots_page(g),
            PAGE_CUSTOM_ITEMS => self.build_custom_items_page(g),
            PAGE_ALL_CUSTOM_ITEMS => self.build_all_custom_items_page(g),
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
        let direct_bone = {
            let mut st = self.state.borrow_mut();
            st.load_career_once(g);
            st.open_to_bone.take()
        };
        if let Some(zone) = direct_bone {
            Ok(self.build_bone_picker_page(g, Some(zone)))
        } else {
            Ok(self.build_main_page(g))
        }
    }

    fn event(&mut self, g: &Game<'_>, m: &mut Menu, event: Event) -> Result<()> {
        let mut closed = false;
        match event {
            Event::Toggled { page, row, on } => {
                match (page, row) {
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
                    (PAGE_SETTINGS, 0) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.carry_props = on;
                        if !on {
                            clear_carried_part(g, &mut st, "carry disabled", None);
                        }
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 1) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.hood_auto_mode = on;
                        if !on && !st.on_duty {
                            withdraw_all_prompts(g, &mut st);
                        }
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 2) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.garage_only = on;
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 3) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.show_garage_blips = on;
                        if !on {
                            remove_garage_blip(g, &mut st);
                        } else {
                            st.last_blip_check_ms = 0;
                        }
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 4) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.enabled = on;
                        if !on {
                            withdraw_all_prompts(g, &mut st);
                        }
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 7) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.paid_parts = on;
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 8) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.auto_open_hood = on;
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 9) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.drop_removed_panels = on;
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 10) => {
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
                    // Main page dynamic dispatch
                    (PAGE_MAIN, r) => {
                        let act = self.state.borrow().main_actions.get(r).copied();
                        match act {
                            Some(MainRowAction::DropCarried) => {
                                let mut st = self.state.borrow_mut();
                                clear_carried_part(g, &mut st, "drop", Some("Dropped carried part."));
                                withdraw_all_prompts(g, &mut st);
                                drop(st);
                                m.close();
                                closed = true;
                            }
                            Some(MainRowAction::ToggleDuty) => {
                                if toggle_mechanic_duty(g, &self.state) {
                                    m.close();
                                    closed = true;
                                }
                            }
                            Some(MainRowAction::BonePicker) => {
                                m.push(self.build_bone_picker_page(g, None))
                            }
                            Some(MainRowAction::Garages) => m.push(self.build_garages_page(g)),
                            Some(MainRowAction::Diagnostics) => {
                                m.push(self.build_diagnostics_page(g))
                            }
                            Some(MainRowAction::Engine) => m.push(self.build_engine_page(g)),
                            Some(MainRowAction::Panels) => m.push(self.build_panels_page(g)),
                            Some(MainRowAction::Wheels) => m.push(self.build_wheels_page(g)),
                            Some(MainRowAction::Custom) => m.push(self.build_custom_page(g)),
                            Some(MainRowAction::WorkOrders) => {
                                m.push(self.build_work_orders_page(g))
                            }
                            Some(MainRowAction::Settings) => m.push(self.build_settings_page()),
                            Some(MainRowAction::EmergencyReset) => {
                                let in_car = player_in_vehicle(g);
                                {
                                    let mut st = self.state.borrow_mut();
                                    st.on_duty = false;
                                    st.seen_vehicle = None;
                                    clear_carried_part(g, &mut st, "reset", None);
                                    cancel_active_job(g, &mut st, None, in_car);
                                    withdraw_all_prompts(g, &mut st);
                                }
                                if !in_car {
                                    natives::clear_mechanic_tasks(g);
                                }
                                m.close();
                                closed = true;
                                let _ = g.notify(
                                    "Interactive Mechanic: Clocked Off Duty, dropped props & cleared tasks.",
                                );
                            }
                            None => {}
                        }
                    }

                    // Context-aware Bone Part Picker
                    (PAGE_BONE_PICKER, r) => {
                        let act = self.state.borrow().bone_picker_actions.get(r).copied();
                        match act {
                            Some(BonePickerAction::Op(op)) => {
                                if let Some(v) = self.target_vehicle(g) {
                                    closed |= self.run_op(g, m, &v, op);
                                }
                            }
                            Some(BonePickerAction::OpenCustomSlots) => {
                                m.push(self.build_custom_slots_page(g))
                            }
                            Some(BonePickerAction::OpenAllCustomItems) => {
                                m.push(self.build_all_custom_items_page(g))
                            }
                            Some(BonePickerAction::OpenRespray) => m.push(self.build_respray_page()),
                            Some(BonePickerAction::OpenPanels) => {
                                m.push(self.build_panels_page(g))
                            }
                            Some(BonePickerAction::OpenWheels) => {
                                m.push(self.build_wheels_page(g))
                            }
                            Some(BonePickerAction::OpenMainMenu) => {
                                m.push(self.build_main_page(g))
                            }
                            _ => {}
                        }
                    }

                    // Garages & Teleport
                    (PAGE_GARAGES, 0) => {
                        if let Some(&idx) = self.state.borrow().sorted_garages.first() {
                            teleport_to_garage(g, &self.state, idx);
                            m.close();
                            closed = true;
                        }
                    }
                    (PAGE_GARAGES, 1) => {
                        if let Some(&idx) = self.state.borrow().sorted_garages.first() {
                            let gar = MECHANIC_GARAGES[idx];
                            let _ = g.set_waypoint(Vec3::new(gar.x, gar.y, gar.z));
                            let _ = g.notify(&format!("GPS waypoint set to {}.", gar.name));
                        }
                    }
                    (PAGE_GARAGES, r) if r >= 2 => {
                        if let Some(&idx) = self.state.borrow().sorted_garages.get(r - 2) {
                            teleport_to_garage(g, &self.state, idx);
                            m.close();
                            closed = true;
                        }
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
                            let d = snapshot_tracked(g, &self.state, &v);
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
                            let d = snapshot_tracked(g, &self.state, &v);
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
                                    let d = snapshot_tracked(g, &self.state, &v);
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
                                    let d = snapshot_tracked(g, &self.state, &v);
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
                            let d = snapshot_tracked(g, &self.state, &v);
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
                    (PAGE_ALL_CUSTOM_ITEMS, r) => {
                        let picked = self.state.borrow().listed_all_custom_items.get(r).copied();
                        if let (Some((hash, _slot, installed)), Some(v)) =
                            (picked, self.target_vehicle(g))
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

                    // Settings cycle rows (rows 5 & 6 after the 5 top toggles)
                    (PAGE_SETTINGS, 5) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.work_duration_ms = next_duration_step(st.cfg.work_duration_ms);
                        st.cfg = st.cfg.clamped();
                        st.save_settings(g);
                    }
                    (PAGE_SETTINGS, 6) => {
                        let mut st = self.state.borrow_mut();
                        st.cfg.prompt_radius_m = next_radius_step(st.cfg.prompt_radius_m);
                        st.cfg = st.cfg.clamped();
                        st.save_settings(g);
                    }
                    _ => {}
                }
                if closed {
                    let mut st = self.state.borrow_mut();
                    st.last_menu_close_ms = g.now_ms();
                    st.menu_watch.note_closed(g.now_ms());
                } else {
                    self.refresh_current_page(g, m);
                }
            }
            Event::Closed => {
                let mut st = self.state.borrow_mut();
                st.last_menu_close_ms = g.now_ms();
                st.menu_watch.note_closed(g.now_ms());
                st.open_to_bone = None;
                withdraw_all_prompts(g, &mut st);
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
        carry_props: m.setting_bool(KEY_CARRY_PROPS).unwrap_or(true),
        hood_auto_mode: m.setting_bool(KEY_HOOD_AUTO_MODE).unwrap_or(true),
        garage_only: m.setting_bool(KEY_GARAGE_ONLY).unwrap_or(false),
        show_garage_blips: m.setting_bool(KEY_SHOW_GARAGE_BLIPS).unwrap_or(true),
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
        "Interactive FiveM-style GTA VI mechanic with physical carried car-part props, Bone Part Picker, Hood-Up Auto-Mode & 32 Leonida garages",
    );

    let cfg = load_initial_config(m);
    let state = Rc::new(RefCell::new(ModState::new(cfg)));

    // Startup heartbeat timer (350 ms) — zero vehicle queries/natives while driving or spawning.
    {
        let st_start = state.clone();
        m.on_start(move |g| {
            st_start.borrow_mut().load_career_once(g);
            let st_tick = st_start.clone();
            let id = g.every(HEARTBEAT_MS, move |g2| mechanic_heartbeat(g2, &st_tick));
            st_start.borrow_mut().heartbeat = Some(id);
            let st_frame = st_start.clone();
            let tick = g.every(0, move |g| {
                carry_frame(g, &mut st_frame.borrow_mut());
                Ok(Flow::Continue)
            });
            st_start.borrow_mut().carry_tick = Some(tick);
            viper::log!(
                "interactive-mechanic v{} ready (carry_props={} hood_auto_mode={} garage_only={} garages={} duration={}ms radius={:.1}m paid={})",
                MOD_VERSION,
                st_start.borrow().cfg.carry_props,
                st_start.borrow().cfg.hood_auto_mode,
                st_start.borrow().cfg.garage_only,
                MECHANIC_GARAGES.len(),
                st_start.borrow().cfg.work_duration_ms,
                st_start.borrow().cfg.prompt_radius_m,
                st_start.borrow().cfg.paid_parts
            );
            Ok(())
        });
    }

    // Clean hot-reload unload: drop & delete any carried prop, stop tasks (only if on foot!), remove blips.
    {
        let st_unload = state.clone();
        m.on_unload(move |g| {
            let in_car = player_in_vehicle(g);
            {
                let mut st = st_unload.borrow_mut();
                st.on_duty = false;
                st.seen_vehicle = None;
                if let Some(id) = st.heartbeat.take() {
                    g.cancel(id);
                }
                if let Some(id) = st.carry_tick.take() {
                    g.cancel(id);
                }
                clear_carried_part(g, &mut st, "unload", None);
                cancel_active_job(g, &mut st, None, in_car);
                withdraw_all_prompts(g, &mut st);
                remove_garage_blip(g, &mut st);
                if let Some(wo) = st.work_order.take() {
                    if let Some(b) = wo.blip {
                        let _ = g.remove_blip(b);
                    }
                }
            }
            if !in_car {
                natives::clear_mechanic_tasks(g);
            }
            viper::log!("interactive-mechanic: unloaded cleanly");
            Ok(())
        });
    }

    // Standardized auto-assigned Mod Menu (`F5`-`F12` in Key Bindings, controller menu chord).
    m.mod_menu(MechanicMenu {
        state: state.clone(),
    });

    // Single non-conflicting walk-around / carry-to-fit context prompt: `[E]` / `D-Pad Right`.
    // Hard-guarded at execution time so it NEVER fires in a vehicle, while a menu is open,
    // or on moving/unsettled cars.
    {
        let st_p = state.clone();
        m.button_prompt(
            ButtonPrompt::new(PROMPT_PRIMARY, PadButton::Right, Key::E).priority(45),
            move |g| {
                if viper::host::any_menu_blocking() {
                    return Ok(());
                }
                let Ok(me) = g.player() else {
                    return Ok(());
                };
                if me.vehicle().ok().flatten().is_some() {
                    let mut st = st_p.borrow_mut();
                    clear_carried_part(g, &mut st, "vehicle entry", None);
                    withdraw_all_prompts(g, &mut st);
                    return Ok(());
                }

                // If currently carrying a physical car part, fit it at the bone or set it down!
                let carry_act = {
                    let st = st_p.borrow();
                    st.carry_prompt_action.zip(
                        st.carried
                            .as_ref()
                            .map(|c| (c.target_veh, c.fit_op, c.label.clone())),
                    )
                };
                if let Some((act, (veh_h, fit_op, lbl))) = carry_act {
                    match act {
                        CarryPromptAction::SetDownScrap => {
                            let mut st = st_p.borrow_mut();
                            clear_carried_part(g, &mut st, "set down", Some(&format!("Set down {lbl}.")));
                            withdraw_all_prompts(g, &mut st);
                        }
                        CarryPromptAction::FitAtBone => {
                            {
                                let mut st = st_p.borrow_mut();
                                clear_carried_part(g, &mut st, "fit", None);
                                withdraw_all_prompts(g, &mut st);
                            }
                            if let (Some(op), Some(veh)) = (fit_op, g.vehicle_from_handle(veh_h)) {
                                if veh.speed().unwrap_or(99.0) < MAX_WORK_VEHICLE_SPEED_MPS {
                                    let _ = begin_mechanic_op(g, &st_p, &veh, op)?;
                                }
                            }
                        }
                    }
                    return Ok(());
                }

                let picked = st_p
                    .borrow()
                    .proximity
                    .as_ref()
                    .map(|p| (p.veh, p.zone, p.prompts.primary_op));
                if let Some((veh_h, zone_opt, op)) = picked {
                    if let Some(zone) = zone_opt {
                        // Active Mechanic Mode at a car bone -> open Bone Part Picker directly for
                        // this exact bone (with 1000ms anti-bounce cooldown on close!).
                        let now = g.now_ms();
                        let cool_ok = now.saturating_sub(st_p.borrow().last_menu_close_ms)
                            >= MENU_REOPEN_COOLDOWN_MS;
                        if cool_ok {
                            {
                                let mut st = st_p.borrow_mut();
                                st.open_to_bone = Some(zone);
                                withdraw_all_prompts(g, &mut st);
                            }
                            g.open_menu();
                        }
                    } else if let Some(veh) = g.vehicle_from_handle(veh_h) {
                        // Closed front hood -> instant `Pop Hood (Start Mechanic Work)`!
                        if veh.speed().unwrap_or(99.0) < MAX_WORK_VEHICLE_SPEED_MPS {
                            let _ = begin_mechanic_op(g, &st_p, &veh, op)?;
                        }
                    }
                }
                Ok(())
            },
        );
    }

    // Optional unbound hotkeys for players who want direct bindings.
    {
        let st_drop = state.clone();
        m.action("drop_carried_part", Key::None, move |g| {
            let mut st = st_drop.borrow_mut();
            if st.carried.is_some() {
                clear_carried_part(g, &mut st, "drop", Some("Dropped carried part."));
                withdraw_all_prompts(g, &mut st);
            }
            Ok(())
        });
    }
    {
        let st_d = state.clone();
        m.action("toggle_mechanic_duty", Key::None, move |g| {
            let _ = toggle_mechanic_duty(g, &st_d);
            Ok(())
        });
    }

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
                "Interactive Mechanic Walk-Around Prompts: {}",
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
            let d = snapshot_tracked(g, &st_i, &v);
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
            let in_car = player_in_vehicle(g);
            {
                let mut st = st_u.borrow_mut();
                st.on_duty = false;
                st.seen_vehicle = None;
                clear_carried_part(g, &mut st, "reset", None);
                cancel_active_job(g, &mut st, None, in_car);
                withdraw_all_prompts(g, &mut st);
            }
            if !in_car {
                natives::clear_mechanic_tasks(g);
            }
            g.notify("Interactive Mechanic: Clocked Off Duty, dropped props & cleared tasks cleanly.")
        });
    }

    // Console commands for diagnostics, duty & garages.
    {
        let st_cmd = state.clone();
        m.command(
            "mechanic_status",
            "Show Interactive Mechanic duty status, config, and Career Stats",
            move |g, _args| {
                let st = st_cmd.borrow();
                let msg = format!(
                    "Interactive Mechanic v{}: on_duty={} garage_only={} prompts={} dur={}ms rad={:.1}m paid={} | Rank: {} (jobs={} installed={} removed={} earned=${})",
                    MOD_VERSION,
                    st.on_duty,
                    st.cfg.garage_only,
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
            "mechanic_duty",
            "Toggle Interactive Mechanic On Duty / Off Duty",
            move |g, _args| {
                let on = toggle_mechanic_duty(g, &st_cmd);
                Ok(Args(vec![Value::Str(String::from(if on {
                    "on_duty"
                } else {
                    "off_duty"
                }))]))
            },
        );
    }

    {
        let st_cmd = state.clone();
        m.command(
            "mechanic_garage",
            "Teleport to the nearest of Leonida's 32 Mechanic Garages",
            move |g, _args| {
                let pos = g
                    .player()
                    .ok()
                    .and_then(|p| p.position().ok())
                    .map(to_pt3)
                    .unwrap_or_default();
                let (idx, gar, _) = nearest_garage(pos);
                teleport_to_garage(g, &st_cmd, idx);
                Ok(Args(vec![Value::Str(gar.name.to_string())]))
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
                let d = snapshot_tracked(g, &st_cmd, &v);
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
            "mechanic_drop",
            "Drop any car part prop currently carried in your hands",
            move |g, _args| {
                let mut st = st_cmd.borrow_mut();
                if st.carried.is_some() {
                    clear_carried_part(g, &mut st, "drop", Some("Dropped carried part."));
                    withdraw_all_prompts(g, &mut st);
                    Ok(Args(vec![Value::Str(String::from("dropped"))]))
                } else {
                    Ok(Args(vec![Value::Str(String::from("not_carrying"))]))
                }
            },
        );
    }

    {
        let st_cmd = state.clone();
        m.command(
            "mechanic_unstuck",
            "Clock Off Duty, drop carried prop, cancel active mechanic job, withdraw prompts, and clear on-foot tasks",
            move |g, _args| {
                let in_car = player_in_vehicle(g);
                {
                    let mut st = st_cmd.borrow_mut();
                    st.on_duty = false;
                    st.seen_vehicle = None;
                    clear_carried_part(g, &mut st, "reset", None);
                    cancel_active_job(g, &mut st, None, in_car);
                    withdraw_all_prompts(g, &mut st);
                }
                if !in_car {
                    natives::clear_mechanic_tasks(g);
                }
                let msg = String::from(
                    "Interactive Mechanic: clocked Off Duty, dropped props, cleared prompts & tasks",
                );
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
    fn removal_carries_the_matching_refit_only() {
        use MechanicOp::*;
        for (remove, fit) in [
            (DetachDoor(DoorSlot::Hood), InstallDoor(DoorSlot::Hood)),
            (RemoveTyre(WheelSlot::FrontLeft), MountTyre(WheelSlot::FrontLeft)),
            (RemoveWindow(WindowSlot::RearLeft), InstallWindow(WindowSlot::RearLeft)),
            (ToggleCustomItem { hash: 42, install: false }, ToggleCustomItem { hash: 42, install: true }),
        ] {
            assert_eq!(removed_part_fit(remove), Some(fit));
            assert_eq!(removed_part_fit(fit), None);
            assert_eq!(carry_spec_for_op(remove), carry_spec_for_op(fit));
        }
    }

    #[test]
    fn default_config_matches_ui_defaults() {
        let c = MechanicConfig::default();
        assert!(c.carry_props);
        assert!(c.hood_auto_mode);
        assert!(!c.garage_only);
        assert!(c.show_garage_blips);
        assert!(c.enabled);
        assert_eq!(c.work_duration_ms, 2_500);
        assert!((c.prompt_radius_m - 2.6).abs() < 1e-5);
        assert!(!c.paid_parts);
        assert!(c.auto_open_hood);
        assert!(!c.drop_removed_panels);
        assert!(!c.play_animations);
    }

    #[test]
    fn mod_starts_off_duty_with_hood_auto_mode_and_carry_props_ready() {
        let st = ModState::new(MechanicConfig::default());
        assert!(!st.on_duty);
        assert!(st.cfg.carry_props);
        assert!(st.cfg.hood_auto_mode);
        assert!(!st.cfg.garage_only);
        assert!(st.carried.is_none());
        assert!(st.detached_by_veh.is_empty());
    }

    #[test]
    fn duration_and_radius_step_cyclers_wrap_cleanly() {
        assert_eq!(next_duration_step(2500), 3500);
        assert_eq!(next_duration_step(7500), 500);
        assert!((next_radius_step(2.6) - 3.0).abs() < 1e-4);
        assert!((next_radius_step(4.8) - 1.6).abs() < 1e-4);
    }
}
