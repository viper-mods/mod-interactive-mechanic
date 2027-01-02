//! Pure, `no_std` domain logic for Interactive Mechanic:
//! - Configuration clamping & defaults
//! - Vehicle bone-proximity & oriented geometric fallback zone resolution
//! - Vehicle diagnostics aggregation & context-sensitive primary/secondary prompt selection
//! - Surgical single-panel / single-window state restoration planner (FiveM `jg-mechanic` /
//!   `jim-mechanic` technique)
//! - Performance tune stages, shop respray presets, part pricing, Customer Work Orders, and
//!   persistent Mechanic Career ranks & progress bars.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Configuration bounds.
pub const WORK_DURATION_MIN_MS: u32 = 500;
pub const WORK_DURATION_MAX_MS: u32 = 10_000;
pub const WORK_DURATION_DEFAULT_MS: u32 = 2_500;

pub const PROMPT_RADIUS_MIN_M: f32 = 1.2;
pub const PROMPT_RADIUS_MAX_M: f32 = 5.0;
pub const PROMPT_RADIUS_DEFAULT_M: f32 = 2.6;

/// Active Mechanic Garage bay radius (meters in XY plane) for clocking On Duty and wrenching.
pub const GARAGE_WORK_RADIUS_M: f32 = 28.0;
/// Distance (meters) past which leaving a garage in Garage Only Mode auto-clocks you Off Duty.
pub const GARAGE_AUTO_OFF_DUTY_RADIUS_M: f32 = 45.0;
/// Settle grace (ms) after leaving a vehicle OR first seeing a newly spawned vehicle handle so
/// spawning/warping into a new car is NEVER touched by any native mid-registration.
pub const VEHICLE_SETTLE_MS: u64 = 1_000;
/// Maximum vehicle speed (m/s) allowed for walk-around mechanic inspection/prompts.
pub const MAX_WORK_VEHICLE_SPEED_MPS: f32 = 0.8;

/// Persistent user workshop settings (synced with `viper_interactive_mechanic.ui.html`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MechanicConfig {
    /// ON by default: physically spawn & carry verified GTA VI car-part props in your hands
    /// and walk up to the matching car bone to bolt them on (or carry detached parts away).
    pub carry_props: bool,
    /// ON by default: lifting any stopped vehicle's hood (or detaching it) automatically activates
    /// Mechanic Mode for that vehicle without needing to open the menu first.
    pub hood_auto_mode: bool,
    /// When true, restricts mechanic work (including Hood-Up Mode) to the 32 Leonida Mechanic Garages.
    pub garage_only: bool,
    pub show_garage_blips: bool,
    pub enabled: bool,
    pub work_duration_ms: u32,
    pub prompt_radius_m: f32,
    pub paid_parts: bool,
    pub auto_open_hood: bool,
    pub drop_removed_panels: bool,
    pub play_animations: bool,
}

impl Default for MechanicConfig {
    fn default() -> Self {
        Self {
            carry_props: true,
            hood_auto_mode: true,
            garage_only: false,
            show_garage_blips: true,
            enabled: true,
            work_duration_ms: WORK_DURATION_DEFAULT_MS,
            prompt_radius_m: PROMPT_RADIUS_DEFAULT_M,
            paid_parts: false,
            auto_open_hood: true,
            drop_removed_panels: false,
            play_animations: false,
        }
    }
}

/// Persistent per-vehicle record of parts detached by the player so closing & reopening the hood
/// (or stepping away and returning) NEVER loses the ability to bolt a detached part back on!
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DetachedParts {
    pub doors: [bool; 6],
    pub tyres: [bool; 4],
    pub windows: [bool; 4],
}

impl DetachedParts {
    pub fn is_empty(&self) -> bool {
        !self.doors.iter().any(|&b| b)
            && !self.tyres.iter().any(|&b| b)
            && !self.windows.iter().any(|&b| b)
    }

    pub fn mark_door_detached(&mut self, slot: DoorSlot) {
        self.doors[slot.index()] = true;
    }

    pub fn mark_door_installed(&mut self, slot: DoorSlot) {
        self.doors[slot.index()] = false;
    }

    pub fn mark_tyre_removed(&mut self, slot: WheelSlot) {
        self.tyres[slot.index()] = true;
    }

    pub fn mark_tyre_mounted(&mut self, slot: WheelSlot) {
        self.tyres[slot.index()] = false;
    }

    pub fn mark_all_tyres_mounted(&mut self) {
        self.tyres = [false; 4];
    }

    pub fn mark_window_removed(&mut self, slot: WindowSlot) {
        self.windows[slot.index()] = true;
    }

    pub fn mark_window_installed(&mut self, slot: WindowSlot) {
        self.windows[slot.index()] = false;
    }

    pub fn clear_all(&mut self) {
        *self = Self::default();
    }
}

/// Verified GTA VI `1.0.2.1` physical car-part prop specification (`trainer/src/data/props.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarryPropSpec {
    pub model_hash: u64,
    pub prop_name: &'static str,
    pub offset: (f32, f32, f32),
    pub rot_deg: (f32, f32, f32),
}

// Catalog candidates, subject to live archetype lookup, from `PROPS` (Groups 16 & 18).
pub const PROP_CAR_BODY_PANEL: CarryPropSpec = CarryPropSpec {
    model_hash: 0xD816_DBA6_AA58_FC41, // Scrap Parts Carbodyparts 02A
    prop_name: "Car Body Panel",
    offset: (0.12, 0.42, -0.05),
    rot_deg: (12.0, 0.0, 90.0),
};
pub const PROP_CAR_DOOR: CarryPropSpec = CarryPropSpec {
    model_hash: 0x3070_6764_18D8_BD7C, // Scrap Car Door 01A
    prop_name: "Car Door",
    offset: (0.10, 0.46, -0.08),
    rot_deg: (5.0, 0.0, 90.0),
};
pub const PROP_TYRE_NEW: CarryPropSpec = CarryPropSpec {
    model_hash: 0x2E67_10B3_E217_B1A7, // Tyre New 01A
    prop_name: "Fresh Tire",
    offset: (0.05, 0.40, -0.05),
    rot_deg: (0.0, 90.0, 0.0),
};
pub const PROP_ENGINE_BLOCK: CarryPropSpec = CarryPropSpec {
    model_hash: 0x2C35_F747_296C_DB66, // Car Engine Block New 01A
    prop_name: "Engine Block",
    offset: (0.0, 0.45, -0.10),
    rot_deg: (0.0, 0.0, 0.0),
};
pub const PROP_CAR_BUMPER: CarryPropSpec = CarryPropSpec {
    model_hash: 0x22AF_ED65_1EA6_09EB, // Scrap Car Bumper 01D
    prop_name: "Car Bumper",
    offset: (0.0, 0.44, -0.06),
    rot_deg: (0.0, 0.0, 0.0),
};
pub const PROP_CAR_EXHAUST: CarryPropSpec = CarryPropSpec {
    model_hash: 0xCA27_64CD_EC32_E2ED, // Scrap Car Exhaust 01A
    prop_name: "Exhaust Pipe",
    offset: (0.06, 0.40, -0.04),
    rot_deg: (0.0, 15.0, 90.0),
};
pub const PROP_CAR_BATTERY: CarryPropSpec = CarryPropSpec {
    model_hash: 0xBA2B_9740_BF8B_A137, // Battery Car 01A
    prop_name: "Car Battery",
    offset: (0.02, 0.38, -0.08),
    rot_deg: (0.0, 0.0, 0.0),
};
pub const PROP_TOOLBOX: CarryPropSpec = CarryPropSpec {
    model_hash: 0x8DFA_AB9C_EE48_F691, // Toolbox 01A
    prop_name: "Mechanic Toolbox",
    offset: (0.04, 0.36, -0.08),
    rot_deg: (0.0, 0.0, 90.0),
};
pub const PROP_SPRAYPAINT: CarryPropSpec = CarryPropSpec {
    model_hash: 0x481C_00EF_09BD_D2AF, // Spraypaint 01A
    prop_name: "Spray Paint Can",
    offset: (0.14, 0.28, -0.02),
    rot_deg: (0.0, 0.0, 0.0),
};
pub const PROP_WASH_BOTTLE: CarryPropSpec = CarryPropSpec {
    model_hash: 0xE0E8_FD68_B2DA_806D, // Car Cleaning Bottle 01A
    prop_name: "Car Detail Bottle",
    offset: (0.14, 0.28, -0.02),
    rot_deg: (0.0, 0.0, 0.0),
};

/// Maps any mechanic install/detach operation to its matching verified GTA VI `1.0.2.1` prop
/// and target vehicle bone zone.
pub fn carry_spec_for_op(op: MechanicOp) -> (CarryPropSpec, VehiclePartZone) {
    match op {
        MechanicOp::InstallDoor(DoorSlot::Hood) | MechanicOp::DetachDoor(DoorSlot::Hood) => {
            (PROP_CAR_BODY_PANEL, VehiclePartZone::EngineBay)
        }
        MechanicOp::InstallDoor(DoorSlot::Trunk) | MechanicOp::DetachDoor(DoorSlot::Trunk) => {
            (PROP_CAR_BODY_PANEL, VehiclePartZone::Door(DoorSlot::Trunk))
        }
        MechanicOp::InstallDoor(slot) | MechanicOp::DetachDoor(slot) => {
            (PROP_CAR_DOOR, VehiclePartZone::Door(slot))
        }
        MechanicOp::MountTyre(slot) | MechanicOp::RemoveTyre(slot) => {
            (PROP_TYRE_NEW, VehiclePartZone::Wheel(slot))
        }
        MechanicOp::MountAllTyres | MechanicOp::SetBulletproofTyres(_) => {
            (PROP_TYRE_NEW, VehiclePartZone::Wheel(WheelSlot::FrontLeft))
        }
        MechanicOp::ServiceEngine | MechanicOp::FullOverhaul | MechanicOp::InstallForgedBlock => {
            (PROP_ENGINE_BLOCK, VehiclePartZone::EngineBay)
        }
        MechanicOp::ServicePetrolTank | MechanicOp::InstallNitrousKit => {
            (PROP_CAR_BATTERY, VehiclePartZone::EngineBay)
        }
        MechanicOp::ApplyTuneStage(_) => (PROP_TOOLBOX, VehiclePartZone::EngineBay),
        MechanicOp::SetDriftTyres(_) => {
            (PROP_TYRE_NEW, VehiclePartZone::Wheel(WheelSlot::FrontLeft))
        }
        MechanicOp::InstallReinforcedSuspension => {
            (PROP_CAR_BUMPER, VehiclePartZone::Wheel(WheelSlot::FrontLeft))
        }
        MechanicOp::InstallPerformanceExhaust => (PROP_CAR_EXHAUST, VehiclePartZone::Exhaust),
        MechanicOp::RepairBody => (PROP_CAR_BUMPER, VehiclePartZone::BodyExterior),
        MechanicOp::WashVehicle => (PROP_WASH_BOTTLE, VehiclePartZone::BodyExterior),
        MechanicOp::ApplyRespray(_) => (PROP_SPRAYPAINT, VehiclePartZone::BodyExterior),
        MechanicOp::InstallWindow(w) | MechanicOp::RemoveWindow(w) => {
            let door = match w {
                WindowSlot::FrontLeft => DoorSlot::FrontLeft,
                WindowSlot::FrontRight => DoorSlot::FrontRight,
                WindowSlot::RearLeft => DoorSlot::RearLeft,
                WindowSlot::RearRight => DoorSlot::RearRight,
            };
            (PROP_CAR_BODY_PANEL, VehiclePartZone::Door(door))
        }
        MechanicOp::ToggleCustomItem { .. } => (PROP_CAR_EXHAUST, VehiclePartZone::BodyExterior),
        MechanicOp::OpenDoor(slot) | MechanicOp::CloseDoor(slot) => {
            (PROP_TOOLBOX, VehiclePartZone::Door(slot))
        }
    }
}

/// Human-friendly short part label for HUD carry prompts (`"Front-Left Door"`, `"Stage 3 Race Tune"`).
pub fn carry_part_label(op: MechanicOp) -> String {
    match op {
        MechanicOp::InstallDoor(s) | MechanicOp::DetachDoor(s) => String::from(s.name()),
        MechanicOp::MountTyre(w) | MechanicOp::RemoveTyre(w) => String::from(w.name()),
        MechanicOp::MountAllTyres => String::from("Fresh Tire Set"),
        MechanicOp::SetBulletproofTyres(true) => String::from("Bulletproof Kevlar Tires"),
        MechanicOp::SetBulletproofTyres(false) => String::from("Standard Street Tires"),
        MechanicOp::InstallWindow(w) | MechanicOp::RemoveWindow(w) => String::from(w.name()),
        MechanicOp::ServiceEngine => String::from("Fresh Engine Parts"),
        MechanicOp::InstallForgedBlock => String::from("Forged Engine Block"),
        MechanicOp::InstallNitrousKit => String::from("Nitrous Oxide (N2O) Kit"),
        MechanicOp::SetDriftTyres(true) => String::from("Drift Slicks Compound"),
        MechanicOp::SetDriftTyres(false) => String::from("Street Grip Tires"),
        MechanicOp::InstallReinforcedSuspension => String::from("Forged Suspension & Hubs"),
        MechanicOp::InstallPerformanceExhaust => String::from("Performance Exhaust Kit"),
        MechanicOp::ServicePetrolTank => String::from("Fuel Line & Tank Kit"),
        MechanicOp::RepairBody => String::from("Bodywork & Bumper Kit"),
        MechanicOp::WashVehicle => String::from("Detailing Kit"),
        MechanicOp::FullOverhaul => String::from("Full Overhaul Kit"),
        MechanicOp::ApplyTuneStage(i) => format!("{} ECU Tune", TuneStage::from_index(i as usize).name),
        MechanicOp::ApplyRespray(i) => {
            let name = RESPRAY_PRESETS.get(i as usize).map_or("Shop Paint", |p| p.name);
            format!("{name} Paint")
        }
        MechanicOp::ToggleCustomItem { hash, .. } => format!("Custom Part ({hash:#010X})"),
        MechanicOp::OpenDoor(s) | MechanicOp::CloseDoor(s) => String::from(s.name()),
    }
}

/// Maximum valid distance (m) from vehicle center for a bone world position to be trusted.
/// Prevents detached/dropped doors lying away from the vehicle from pulling the reinstall zone away!
pub const MAX_TRUSTED_BONE_OFFSET_M: f32 = 4.5;

/// Hood angle ratio threshold above which a vehicle's hood is considered open (`DOOR_HOOD = 4`).
pub const HOOD_OPEN_THRESHOLD: f32 = 0.15;

/// Pure check: is the player standing right in front of the vehicle's hood (and NOT by the side
/// doors, where they're simply entering/exiting the car)? Uses pure vehicle local-space projection
/// so ZERO extra raw bone natives are needed while the hood is closed!
pub fn is_standing_at_front_hood(
    player_pos: Pt3,
    veh_pos: Pt3,
    veh_basis: [Pt3; 3],
    max_dist_m: f32,
) -> bool {
    let rel = player_pos.sub(veh_pos);
    let local_x = rel.dot(veh_basis[0]); // right (+X) / left (-X)
    let local_y = rel.dot(veh_basis[1]); // forward (+Y) / rear (-Y)
    let local_z = rel.dot(veh_basis[2]); // up (+Z)
    // Must be in front of the windshield/front axle and aligned with the hood width,
    // never on the side doors (`local_y ~ 0.15, |local_x| > 1.1`).
    if local_y < 1.05 || local_x.abs() > 1.45 || local_z.abs() > 1.8 {
        return false;
    }
    let hood_nose = veh_pos
        .add(veh_basis[1].scale(2.25))
        .add(veh_basis[2].scale(0.2));
    player_pos.dist(hood_nose) <= max_dist_m.clamp(1.6, 3.2)
}

/// Evaluates whether Mechanic Mode is active for a specific vehicle right now:
/// - Either explicitly clocked `on_duty` (respecting `garage_only`), OR
/// - `hood_auto_mode` is enabled AND the vehicle's hood is open (`> 0.15`) or removed/broken
///   (also respecting `garage_only`).
pub fn evaluate_vehicle_mechanic_gate(
    on_duty: bool,
    hood_auto_mode: bool,
    garage_only: bool,
    hood_open_or_missing: bool,
    player_pos: Pt3,
) -> DutyGate {
    if garage_only {
        let (idx, g, dist) = nearest_garage(player_pos);
        if dist > GARAGE_WORK_RADIUS_M {
            return DutyGate::OutsideGarage {
                nearest_idx: idx,
                nearest_name: g.name,
                dist_m: dist,
            };
        }
    }
    if on_duty || (hood_auto_mode && hood_open_or_missing) {
        DutyGate::Allowed
    } else {
        DutyGate::OffDuty
    }
}

/// Strictly bounded crouch duration in ms (NEVER `-1`, always `500..=3500`) so a crouch posture
/// can never get stuck indefinitely.
pub fn bounded_crouch_ms(work_duration_ms: u32) -> i32 {
    work_duration_ms.clamp(500, 3_500) as i32
}

/// Pure safety rule: NEVER call `CLEAR_PED_TASKS` when the player is seated inside a vehicle
/// (e.g., after entering or spawning into a new car), or RAGE aborts the driver/seat task.
pub fn should_clear_tasks_on_cancel(playing_anim: bool, player_in_vehicle: bool) -> bool {
    playing_anim && !player_in_vehicle
}

/// Quiet window (ms) after ANY VIper menu (this mod's OR another mod's, e.g. the Trainer's
/// Vehicles page) stops blocking input, during which Interactive Mechanic offers no prompt and
/// touches no vehicle. A Trainer "Spawn vehicle" is chosen from a menu: the new car appears and the
/// player is warped into it right as that menu closes, while the menu host still holds the game's
/// controls until every menu key/button is released. Staying fully passive through that window
/// means this mod can never be part of the spawn/warp or of the host's release of the controls.
pub const ANY_MENU_SETTLE_MS: u64 = 1_500;

/// Edge of the shared "some VIper menu is blocking input" state seen by [`MenuWatch::observe`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEdge {
    Opened,
    Closed,
}

/// Tracks whether ANY VIper menu (from any mod) is up, across heartbeats, so the mod can stay
/// passive while one is open and for [`ANY_MENU_SETTLE_MS`] after the last one closes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuWatch {
    pub open: bool,
    /// `now_ms` of the last observed open -> closed edge (0 = never closed yet).
    pub last_close_ms: u64,
}

impl MenuWatch {
    /// Feeds the current `any_menu_blocking()` reading; returns the edge when it changed.
    pub fn observe(&mut self, open: bool, now_ms: u64) -> Option<MenuEdge> {
        if open == self.open {
            return None;
        }
        self.open = open;
        if open {
            Some(MenuEdge::Opened)
        } else {
            self.last_close_ms = now_ms.max(1);
            Some(MenuEdge::Closed)
        }
    }

    /// Marks a close this mod caused itself (e.g. `m.close()` from a menu action), so the quiet
    /// window also starts when the heartbeat never saw the menu as open.
    pub fn note_closed(&mut self, now_ms: u64) {
        self.open = false;
        self.last_close_ms = self.last_close_ms.max(now_ms.max(1));
    }

    /// `true` once no menu is up and the quiet window after the last close has passed.
    pub fn world_scan_allowed(&self, now_ms: u64) -> bool {
        if self.open {
            return false;
        }
        self.last_close_ms == 0 || now_ms.saturating_sub(self.last_close_ms) >= ANY_MENU_SETTLE_MS
    }
}

/// Remembers the last value of a boolean signal and reports only its changes (for compact,
/// transition-only diagnostics in the VIper log instead of per-heartbeat spam).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EdgeLatch {
    last: Option<bool>,
}

impl EdgeLatch {
    /// Returns `Some(value)` on the first observation and whenever `value` changes.
    pub fn observe(&mut self, value: bool) -> Option<bool> {
        if self.last == Some(value) {
            return None;
        }
        self.last = Some(value);
        Some(value)
    }
}

/// Pure safety gate ensuring mid-spawn, moving, or just-exited vehicles are NEVER touched by
/// background native snapshots or button prompts.
pub fn vehicle_ready_for_mechanic(
    player_in_vehicle: bool,
    now_ms: u64,
    last_in_vehicle_ms: u64,
    veh_first_seen_ms: Option<u64>,
    veh_speed_mps: f32,
) -> bool {
    if player_in_vehicle {
        return false;
    }
    if !veh_speed_mps.is_finite() || veh_speed_mps >= MAX_WORK_VEHICLE_SPEED_MPS {
        return false;
    }
    if last_in_vehicle_ms > 0 && now_ms.saturating_sub(last_in_vehicle_ms) < VEHICLE_SETTLE_MS {
        return false;
    }
    match veh_first_seen_ms {
        Some(first) => now_ms.saturating_sub(first) >= VEHICLE_SETTLE_MS,
        None => false,
    }
}

/// A verified GTA VI `1.0.2.1` Leonida Pay 'n' Spray or Auto Shop location.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MechanicGarage {
    pub name: &'static str,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl MechanicGarage {
    #[cfg(test)]
    pub const fn pos(&self) -> Pt3 {
        Pt3::new(self.x, self.y, self.z)
    }

    pub fn dist_2d(&self, p: Pt3) -> f32 {
        let dx = p.x - self.x;
        let dy = p.y - self.y;
        sqrt_f32(dx * dx + dy * dy)
    }
}

/// All 32 verified GTA VI `1.0.2.1` Leonida Pay 'n' Spray & Auto Shops.
pub const MECHANIC_GARAGES: [MechanicGarage; 32] = [
    MechanicGarage { name: "Pay 'n' Spray - Ocean Beach", x: 1823.70, y: 917.30, z: 3.90 },
    MechanicGarage { name: "Pay 'n' Spray - Washington Beach", x: 1488.30, y: 2146.10, z: 5.50 },
    MechanicGarage { name: "Pay 'n' Spray - Downtown", x: -632.40, y: -252.90, z: 3.00 },
    MechanicGarage { name: "Pay 'n' Spray - La Perle", x: -1134.30, y: 1208.30, z: 6.70 },
    MechanicGarage { name: "Pay 'n' Spray - Stockyard", x: -443.70, y: 1766.10, z: 3.10 },
    MechanicGarage { name: "Pay 'n' Spray - Balsero", x: -1828.90, y: 357.10, z: 3.40 },
    MechanicGarage { name: "Vice Auto Customs", x: -1611.90, y: 390.00, z: 6.80 },
    MechanicGarage { name: "Rideout Customs", x: -872.30, y: 975.00, z: 4.80 },
    MechanicGarage { name: "Stockyard Speedshop", x: -250.40, y: 1957.70, z: 3.50 },
    MechanicGarage { name: "Lowballers Customs", x: -2243.80, y: 287.40, z: 4.70 },
    MechanicGarage { name: "Euroform Automotive", x: -1151.40, y: -126.50, z: 3.50 },
    MechanicGarage { name: "Vice Vinyl", x: -398.70, y: 1686.50, z: 10.30 },
    MechanicGarage { name: "Pay 'n' Spray - Waxman Island", x: 135.00, y: 289.90, z: 2.90 },
    MechanicGarage { name: "Pay 'n' Spray - Salton", x: -1572.70, y: -1630.20, z: 3.70 },
    MechanicGarage { name: "Pay 'n' Spray - Waning Sands", x: 313.10, y: 3752.30, z: 10.00 },
    MechanicGarage { name: "Pay 'n' Spray - Ambrosia", x: -2703.90, y: 4013.30, z: 24.80 },
    MechanicGarage { name: "Pay 'n' Spray - Port Gellhorn", x: -6584.70, y: 3905.20, z: 1.50 },
    MechanicGarage { name: "Pay 'n' Spray - Grassrivers", x: -6302.80, y: -665.80, z: 8.60 },
    MechanicGarage { name: "Pay 'n' Spray - Hamlet", x: -2965.90, y: -3442.30, z: 9.00 },
    MechanicGarage { name: "Pay 'n' Spray - Key Lento", x: -2479.00, y: -6044.70, z: 3.10 },
    MechanicGarage { name: "Coastal Auto Care", x: -3092.30, y: -6616.10, z: 2.40 },
    MechanicGarage { name: "Pay 'n' Spray - Watson Bay", x: -4980.50, y: -3443.70, z: 4.50 },
    MechanicGarage { name: "Pay 'n' Spray - Southwind", x: -6428.30, y: -6280.70, z: 3.20 },
    MechanicGarage { name: "Pay 'n' Spray - West Vice-Dale County", x: -4206.40, y: -264.90, z: 11.10 },
    MechanicGarage { name: "Capri Classic", x: -6633.10, y: -133.90, z: 7.00 },
    MechanicGarage { name: "Ledford Motorcycle Workshop", x: -5520.90, y: 6951.80, z: 6.00 },
    MechanicGarage { name: "Mud Club Auto Repair", x: -3959.20, y: 5004.60, z: 18.40 },
    MechanicGarage { name: "One-Eyed Willie's Auto Shop", x: -1850.20, y: 5649.40, z: 28.70 },
    MechanicGarage { name: "Pay 'n' Spray - Grayson", x: -5746.90, y: 6637.10, z: 14.70 },
    MechanicGarage { name: "Pay 'n' Spray - Millport", x: -1077.50, y: 6522.10, z: 28.70 },
    MechanicGarage { name: "Wasteland Off-Road", x: -6291.90, y: 4226.60, z: 24.00 },
    MechanicGarage { name: "Whisler Motorsport", x: -6407.60, y: 2615.10, z: 17.10 },
];

/// Returns `(index, garage, 2D distance in meters)` for the closest Mechanic Garage to `pos`.
pub fn nearest_garage(pos: Pt3) -> (usize, &'static MechanicGarage, f32) {
    let mut best_idx = 0usize;
    let mut best_dist = MECHANIC_GARAGES[0].dist_2d(pos);
    for (i, g) in MECHANIC_GARAGES.iter().enumerate().skip(1) {
        let d = g.dist_2d(pos);
        if d < best_dist {
            best_dist = d;
            best_idx = i;
        }
    }
    (best_idx, &MECHANIC_GARAGES[best_idx], best_dist)
}

/// Returns the Mechanic Garage the player is currently inside (`<= GARAGE_WORK_RADIUS_M`), if any.
pub fn active_garage(pos: Pt3) -> Option<(usize, &'static MechanicGarage, f32)> {
    let (idx, g, d) = nearest_garage(pos);
    (d <= GARAGE_WORK_RADIUS_M).then_some((idx, g, d))
}

/// All 32 garages sorted closest-first from `pos`.
pub fn garages_sorted_by_distance(pos: Pt3) -> Vec<(usize, &'static MechanicGarage, f32)> {
    let mut list: Vec<(usize, &'static MechanicGarage, f32)> = MECHANIC_GARAGES
        .iter()
        .enumerate()
        .map(|(i, g)| (i, g, g.dist_2d(pos)))
        .collect();
    list.sort_by(|a, b| a.2.total_cmp(&b.2));
    list
}

/// Result of checking whether mechanic work / prompts are permitted right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DutyGate {
    Allowed,
    OffDuty,
    OutsideGarage {
        nearest_idx: usize,
        nearest_name: &'static str,
        dist_m: f32,
    },
}

/// Pure FiveM-style duty & garage gate:
/// - Always requires `on_duty == true` (zero background activity when Off Duty!).
/// - When `garage_only == true` (default), also requires standing inside a Mechanic Garage bay.
#[cfg(test)]
pub fn evaluate_duty_gate(on_duty: bool, garage_only: bool, player_pos: Pt3) -> DutyGate {
    if !on_duty {
        return DutyGate::OffDuty;
    }
    if garage_only {
        let (idx, g, dist) = nearest_garage(player_pos);
        if dist > GARAGE_WORK_RADIUS_M {
            return DutyGate::OutsideGarage {
                nearest_idx: idx,
                nearest_name: g.name,
                dist_m: dist,
            };
        }
    }
    DutyGate::Allowed
}

/// Formats a distance in meters as `"18m"` or `"1.4km"`.
pub fn format_distance_m(dist_m: f32) -> String {
    if !dist_m.is_finite() || dist_m < 0.0 {
        return String::from("0m");
    }
    if dist_m >= 1000.0 {
        format!("{:.1}km", dist_m / 1000.0)
    } else {
        format!("{}m", (dist_m + 0.5) as u32)
    }
}

impl MechanicConfig {
    pub fn clamped(mut self) -> Self {
        self.work_duration_ms = self
            .work_duration_ms
            .clamp(WORK_DURATION_MIN_MS, WORK_DURATION_MAX_MS);
        if !self.prompt_radius_m.is_finite() {
            self.prompt_radius_m = PROMPT_RADIUS_DEFAULT_M;
        } else {
            self.prompt_radius_m = self
                .prompt_radius_m
                .clamp(PROMPT_RADIUS_MIN_M, PROMPT_RADIUS_MAX_M);
        }
        self
    }
}

/// Simple `no_std` 3D point for pure geometry math (testable on host without runtime symbols).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pt3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Pt3 {
    #[cfg(test)]
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    pub fn is_nonzero(self) -> bool {
        self.is_finite() && (self.x * self.x + self.y * self.y + self.z * self.z) > 1e-4
    }

    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    pub fn dist_sq(self, o: Self) -> f32 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        let dz = self.z - o.z;
        dx * dx + dy * dy + dz * dz
    }

    pub fn dist(self, o: Self) -> f32 {
        sqrt_f32(self.dist_sq(o))
    }
}

/// `no_std`-safe square root via Newton-Raphson iterations.
pub fn sqrt_f32(x: f32) -> f32 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    let mut g = f32::from_bits((x.to_bits() >> 1) + 0x1FC0_0000);
    g = 0.5 * (g + x / g);
    g = 0.5 * (g + x / g);
    g = 0.5 * (g + x / g);
    g
}

/// Door / body panel slots matching GTA VI's `Door` indices `0..=5`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DoorSlot {
    FrontLeft = 0,
    FrontRight = 1,
    RearLeft = 2,
    RearRight = 3,
    Hood = 4,
    Trunk = 5,
}

impl DoorSlot {
    pub const ALL: [DoorSlot; 6] = [
        DoorSlot::FrontLeft,
        DoorSlot::FrontRight,
        DoorSlot::RearLeft,
        DoorSlot::RearRight,
        DoorSlot::Hood,
        DoorSlot::Trunk,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn script_index(self) -> i32 {
        self as i32
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::FrontLeft => "Front-Left Door",
            Self::FrontRight => "Front-Right Door",
            Self::RearLeft => "Rear-Left Door",
            Self::RearRight => "Rear-Right Door",
            Self::Hood => "Hood",
            Self::Trunk => "Trunk",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::FrontLeft => "FL Door",
            Self::FrontRight => "FR Door",
            Self::RearLeft => "RL Door",
            Self::RearRight => "RR Door",
            Self::Hood => "Hood",
            Self::Trunk => "Trunk",
        }
    }

    pub const fn bone_name(self) -> &'static str {
        match self {
            Self::FrontLeft => "door_dside_f",
            Self::FrontRight => "door_pside_f",
            Self::RearLeft => "door_dside_r",
            Self::RearRight => "door_pside_r",
            Self::Hood => "bonnet",
            Self::Trunk => "boot",
        }
    }

    /// Fallback local-space offset `(right, forward, up)` in meters from vehicle center.
    pub const fn local_fallback(self) -> (f32, f32, f32) {
        match self {
            Self::FrontLeft => (-1.05, 0.45, 0.2),
            Self::FrontRight => (1.05, 0.45, 0.2),
            Self::RearLeft => (-1.05, -0.65, 0.2),
            Self::RearRight => (1.05, -0.65, 0.2),
            Self::Hood => (0.0, 1.95, 0.35),
            Self::Trunk => (0.0, -2.05, 0.35),
        }
    }

    pub const fn part_price(self) -> u32 {
        match self {
            Self::Hood => 280,
            Self::Trunk => 240,
            _ => 220,
        }
    }
}

/// Primary 4-wheel slots (`FL`, `FR`, `RL`, `RR`), mapping to RAGE script tyre indices `0, 1, 4, 5`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WheelSlot {
    FrontLeft = 0,
    FrontRight = 1,
    RearLeft = 2,
    RearRight = 3,
}

impl WheelSlot {
    pub const ALL: [WheelSlot; 4] = [
        WheelSlot::FrontLeft,
        WheelSlot::FrontRight,
        WheelSlot::RearLeft,
        WheelSlot::RearRight,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::FrontLeft),
            1 => Some(Self::FrontRight),
            2 => Some(Self::RearLeft),
            3 => Some(Self::RearRight),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::FrontLeft => "Front-Left Tire",
            Self::FrontRight => "Front-Right Tire",
            Self::RearLeft => "Rear-Left Tire",
            Self::RearRight => "Rear-Right Tire",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::FrontLeft => "FL Tire",
            Self::FrontRight => "FR Tire",
            Self::RearLeft => "RL Tire",
            Self::RearRight => "RR Tire",
        }
    }

    pub const fn bone_name(self) -> &'static str {
        match self {
            Self::FrontLeft => "wheel_lf",
            Self::FrontRight => "wheel_rf",
            Self::RearLeft => "wheel_lr",
            Self::RearRight => "wheel_rr",
        }
    }

    pub const fn local_fallback(self) -> (f32, f32, f32) {
        match self {
            Self::FrontLeft => (-0.98, 1.35, -0.25),
            Self::FrontRight => (0.98, 1.35, -0.25),
            Self::RearLeft => (-0.98, -1.35, -0.25),
            Self::RearRight => (0.98, -1.35, -0.25),
        }
    }
}

/// Vehicle door/side windows (`0..=3`: FL, FR, RL, RR).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowSlot {
    FrontLeft = 0,
    FrontRight = 1,
    RearLeft = 2,
    RearRight = 3,
}

impl WindowSlot {
    pub const ALL: [WindowSlot; 4] = [
        WindowSlot::FrontLeft,
        WindowSlot::FrontRight,
        WindowSlot::RearLeft,
        WindowSlot::RearRight,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn script_index(self) -> i32 {
        self as i32
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::FrontLeft => "Front-Left Window",
            Self::FrontRight => "Front-Right Window",
            Self::RearLeft => "Rear-Left Window",
            Self::RearRight => "Rear-Right Window",
        }
    }
}

/// Walk-around physical inspection/interaction zones around a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VehiclePartZone {
    EngineBay,
    Door(DoorSlot),
    Wheel(WheelSlot),
    Exhaust,
    BodyExterior,
}

impl VehiclePartZone {
    pub const fn label(self) -> &'static str {
        match self {
            Self::EngineBay => "Engine Bay",
            Self::Door(d) => d.name(),
            Self::Wheel(w) => w.name(),
            Self::Exhaust => "Exhaust / Rear",
            Self::BodyExterior => "Vehicle Body",
        }
    }
}

/// All bone world positions sampled for a vehicle (optional per bone; `None` falls back to local geometry).
#[derive(Clone, Copy, Debug, Default)]
pub struct VehicleBonePositions {
    pub engine: Option<Pt3>,
    pub doors: [Option<Pt3>; 6],
    pub wheels: [Option<Pt3>; 4],
    pub exhaust: Option<Pt3>,
}

/// Result of resolving which physical part of a vehicle the player is standing next to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneHit {
    pub zone: VehiclePartZone,
    pub distance_m: f32,
    pub anchor: Pt3,
}

fn world_from_local(veh_pos: Pt3, basis: [Pt3; 3], local: (f32, f32, f32)) -> Pt3 {
    let [right, fwd, up] = basis;
    veh_pos
        .add(right.scale(local.0))
        .add(fwd.scale(local.1))
        .add(up.scale(local.2))
}

/// Picks the closest reachable physical part zone on a vehicle within `radius_m`.
///
/// Prefers real GTA VI bone world positions when present & finite, and seamlessly falls back to
/// oriented vehicle-local coordinates so every vehicle class works cleanly.
pub fn resolve_closest_zone(
    player_pos: Pt3,
    veh_pos: Pt3,
    basis: [Pt3; 3],
    bones: &VehicleBonePositions,
    diag: &VehicleDiagnostics,
    radius_m: f32,
) -> Option<ZoneHit> {
    if !player_pos.is_finite() || !veh_pos.is_finite() || radius_m <= 0.0 {
        return None;
    }

    let mut best: Option<ZoneHit> = None;
    let mut consider = |zone: VehiclePartZone, pt: Pt3, bias_m: f32| {
        if !pt.is_finite() {
            return;
        }
        let d = player_pos.dist(pt);
        if d <= radius_m {
            let eff = (d + bias_m).max(0.0);
            let best_eff = best.map(|b| b.distance_m).unwrap_or(f32::MAX);
            if eff < best_eff {
                best = Some(ZoneHit {
                    zone,
                    distance_m: eff,
                    anchor: pt,
                });
            }
        }
    };

    // Engine bay (slight priority when standing at the front so hood/engine wins cleanly over front wheels).
    let bone_near_veh = |opt: Option<Pt3>| {
        opt.filter(|p| p.is_nonzero() && p.dist(veh_pos) <= MAX_TRUSTED_BONE_OFFSET_M)
    };
    let engine_pt = if diag.door_broken[DoorSlot::Hood.index()] {
        bone_near_veh(bones.engine)
            .unwrap_or_else(|| world_from_local(veh_pos, basis, (0.0, 2.0, 0.35)))
    } else {
        bone_near_veh(bones.engine)
            .or_else(|| bone_near_veh(bones.doors[DoorSlot::Hood.index()]))
            .unwrap_or_else(|| world_from_local(veh_pos, basis, (0.0, 2.0, 0.35)))
    };
    consider(VehiclePartZone::EngineBay, engine_pt, -0.18);

    // Side doors and trunk (hood is handled under EngineBay so front-end prompts stay unified).
    for slot in [
        DoorSlot::FrontLeft,
        DoorSlot::FrontRight,
        DoorSlot::RearLeft,
        DoorSlot::RearRight,
        DoorSlot::Trunk,
    ] {
        if !diag.door_exists[slot.index()] && !diag.door_broken[slot.index()] {
            continue;
        }
        // CRITICAL: When a door is detached/broken, ALWAYS anchor the reinstall zone at the
        // vehicle-local doorway so a missing or ground-dropped bone can NEVER make reinstall unreachable!
        let pt = if diag.door_broken[slot.index()] {
            world_from_local(veh_pos, basis, slot.local_fallback())
        } else {
            bone_near_veh(bones.doors[slot.index()])
                .unwrap_or_else(|| world_from_local(veh_pos, basis, slot.local_fallback()))
        };
        consider(VehiclePartZone::Door(slot), pt, -0.05);
    }

    // Wheels (only when vehicle actually has wheels).
    if diag.wheel_count >= 2 {
        for slot in WheelSlot::ALL {
            if diag.wheel_count == 2
                && matches!(slot, WheelSlot::FrontRight | WheelSlot::RearRight)
            {
                continue;
            }
            let pt = bone_near_veh(bones.wheels[slot.index()])
                .unwrap_or_else(|| world_from_local(veh_pos, basis, slot.local_fallback()));
            // Broken/flat tires get a slight bias so mounting a replacement tire feels effortless.
            let bias = if diag.tyre_burst[slot.index()] {
                -0.15
            } else {
                0.0
            };
            consider(VehiclePartZone::Wheel(slot), pt, bias);
        }
    }

    // Exhaust / rear fallback.
    let exhaust_pt = bones
        .exhaust
        .filter(|p| p.is_nonzero())
        .unwrap_or_else(|| world_from_local(veh_pos, basis, (0.0, -2.25, 0.1)));
    consider(VehiclePartZone::Exhaust, exhaust_pt, 0.12);

    // Broad exterior fallback if standing right next to a large/unusual vehicle.
    if best.is_none() && player_pos.dist(veh_pos) <= radius_m + 1.8 {
        best = Some(ZoneHit {
            zone: VehiclePartZone::BodyExterior,
            distance_m: player_pos.dist(veh_pos),
            anchor: veh_pos,
        });
    }

    best
}

/// Complete diagnostic snapshot of a live vehicle.
#[derive(Clone, Debug, PartialEq)]
pub struct VehicleDiagnostics {
    pub engine_hp: f32,
    pub body_hp: f32,
    pub petrol_hp: f32,
    pub dirt: f32,
    pub engine_on: bool,
    pub driveable: bool,
    pub power_pct: f32,
    pub bulletproof_tyres: bool,
    pub door_count: u32,
    pub door_exists: [bool; 6],
    pub door_broken: [bool; 6],
    pub door_damaged: [bool; 6],
    pub door_open: [bool; 6],
    pub wheel_count: u32,
    pub wheels_removed: [bool; 4],
    pub tyre_burst: [bool; 4],
    pub tyre_on_rim: [bool; 4],
    pub window_intact: [bool; 4],
    pub left_headlight_damaged: bool,
    pub right_headlight_damaged: bool,
}

impl Default for VehicleDiagnostics {
    fn default() -> Self {
        Self {
            engine_hp: 1000.0,
            body_hp: 1000.0,
            petrol_hp: 1000.0,
            dirt: 0.0,
            engine_on: false,
            driveable: true,
            power_pct: 0.0,
            bulletproof_tyres: false,
            door_count: 6,
            door_exists: [true; 6],
            door_broken: [false; 6],
            door_damaged: [false; 6],
            door_open: [false; 6],
            wheel_count: 4,
            wheels_removed: [false; 4],
            tyre_burst: [false; 4],
            tyre_on_rim: [false; 4],
            window_intact: [true; 4],
            left_headlight_damaged: false,
            right_headlight_damaged: false,
        }
    }
}

impl VehicleDiagnostics {
    /// Merges persistent tracked detached parts into live native diagnostics so closing & reopening
    /// the hood NEVER loses track of a detached door, hood, trunk, tire, or window.
    pub fn merge_detached(&mut self, tracked: &DetachedParts) {
        for i in 0..6 {
            if tracked.doors[i] {
                self.door_broken[i] = true;
                self.door_exists[i] = true;
            }
        }
        for i in 0..4 {
            if tracked.tyres[i] {
                self.wheels_removed[i] = true;
                self.tyre_burst[i] = true;
                self.tyre_on_rim[i] = true;
            }
            if tracked.windows[i] {
                self.window_intact[i] = false;
            }
        }
    }

    pub fn engine_pct(&self) -> u8 {
        ((self.engine_hp.clamp(0.0, 1000.0) / 10.0) + 0.5) as u8
    }

    pub fn body_pct(&self) -> u8 {
        ((self.body_hp.clamp(0.0, 1000.0) / 10.0) + 0.5) as u8
    }

    pub fn petrol_pct(&self) -> u8 {
        ((self.petrol_hp.clamp(0.0, 1000.0) / 10.0) + 0.5) as u8
    }

    pub fn dirt_pct(&self) -> u8 {
        ((self.dirt.clamp(0.0, 1.0) * 100.0) + 0.5) as u8
    }

    pub fn broken_door_count(&self) -> usize {
        self.door_broken.iter().filter(|&&b| b).count()
    }

    pub fn burst_tyre_count(&self) -> usize {
        self.tyre_burst.iter().filter(|&&b| b).count()
    }

    pub fn broken_window_count(&self) -> usize {
        self.window_intact.iter().filter(|&&ok| !ok).count()
    }

    pub fn damaged_headlight_count(&self) -> usize {
        usize::from(self.left_headlight_damaged) + usize::from(self.right_headlight_damaged)
    }

    /// Weighted 0..=100% overall mechanical & cosmetic condition score.
    pub fn overall_condition_pct(&self) -> u8 {
        let eng = self.engine_hp.clamp(0.0, 1000.0) / 1000.0;
        let body = self.body_hp.clamp(0.0, 1000.0) / 1000.0;
        let door_pen = (self.broken_door_count() as f32) * 0.08;
        let tyre_pen = (self.burst_tyre_count() as f32) * 0.09;
        let win_pen = (self.broken_window_count() as f32) * 0.03;
        let dirt_pen = self.dirt.clamp(0.0, 1.0) * 0.06;
        let score = (eng * 0.55 + body * 0.45 - door_pen - tyre_pen - win_pen - dirt_pen)
            .clamp(0.0, 1.0);
        ((score * 100.0) + 0.5) as u8
    }

    pub fn engine_status_label(&self) -> &'static str {
        let p = self.engine_pct();
        if p >= 95 {
            "Mint"
        } else if p >= 70 {
            "Worn"
        } else if p >= 40 {
            "Smoking"
        } else {
            "Critical"
        }
    }
}

/// Every concrete mechanic work operation (triggered either from walk-around prompts or the menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MechanicOp {
    OpenDoor(DoorSlot),
    CloseDoor(DoorSlot),
    DetachDoor(DoorSlot),
    InstallDoor(DoorSlot),
    RemoveTyre(WheelSlot),
    MountTyre(WheelSlot),
    MountAllTyres,
    SetBulletproofTyres(bool),
    RemoveWindow(WindowSlot),
    InstallWindow(WindowSlot),
    ServiceEngine,
    InstallForgedBlock,
    InstallNitrousKit,
    SetDriftTyres(bool),
    InstallReinforcedSuspension,
    InstallPerformanceExhaust,
    ServicePetrolTank,
    RepairBody,
    WashVehicle,
    FullOverhaul,
    ApplyTuneStage(u8),
    ApplyRespray(u8),
    ToggleCustomItem { hash: u32, install: bool },
}

/// Which GTA VI mechanic scenario animation best matches an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkAnimKind {
    InspectEngine,
    WeldPanel,
    TireWork,
    WashBuff,
    ToolboxTune,
    QuickToggle,
}

impl MechanicOp {
    /// Whether this action is instant (opening/closing a latched door) vs a timed wrench/service job.
    pub const fn is_instant(self) -> bool {
        matches!(self, Self::OpenDoor(_) | Self::CloseDoor(_))
    }

    pub const fn anim_kind(self) -> WorkAnimKind {
        match self {
            Self::OpenDoor(_) | Self::CloseDoor(_) => WorkAnimKind::QuickToggle,
            Self::ServiceEngine
            | Self::InstallForgedBlock
            | Self::InstallNitrousKit
            | Self::ServicePetrolTank => WorkAnimKind::InspectEngine,
            Self::DetachDoor(_)
            | Self::InstallDoor(_)
            | Self::RemoveWindow(_)
            | Self::InstallWindow(_)
            | Self::RepairBody
            | Self::InstallReinforcedSuspension => WorkAnimKind::WeldPanel,
            Self::RemoveTyre(_)
            | Self::MountTyre(_)
            | Self::MountAllTyres
            | Self::SetBulletproofTyres(_)
            | Self::SetDriftTyres(_) => WorkAnimKind::TireWork,
            Self::WashVehicle | Self::ApplyRespray(_) => WorkAnimKind::WashBuff,
            Self::ApplyTuneStage(_)
            | Self::InstallPerformanceExhaust
            | Self::ToggleCustomItem { .. }
            | Self::FullOverhaul => WorkAnimKind::ToolboxTune,
        }
    }

    /// Cost in dollars when `paid_parts == true` (0 for Free Workshop mode or removal/open/close).
    pub const fn part_cost(self) -> u32 {
        match self {
            Self::OpenDoor(_)
            | Self::CloseDoor(_)
            | Self::DetachDoor(_)
            | Self::RemoveTyre(_)
            | Self::RemoveWindow(_)
            | Self::SetBulletproofTyres(false)
            | Self::ToggleCustomItem { install: false, .. } => 0,
            Self::InstallDoor(d) => d.part_price(),
            Self::MountTyre(_) => 140,
            Self::MountAllTyres => 480,
            Self::SetBulletproofTyres(true) => 850,
            Self::InstallWindow(_) => 110,
            Self::ServiceEngine => 450,
            Self::InstallForgedBlock => 950,
            Self::InstallNitrousKit => 650,
            Self::SetDriftTyres(true) => 420,
            Self::SetDriftTyres(false) => 220,
            Self::InstallReinforcedSuspension => 750,
            Self::InstallPerformanceExhaust => 520,
            Self::ServicePetrolTank => 260,
            Self::RepairBody => 320,
            Self::WashVehicle => 60,
            Self::FullOverhaul => 1_200,
            Self::ApplyTuneStage(idx) => TuneStage::from_index(idx as usize).price,
            Self::ApplyRespray(_) => 250,
            Self::ToggleCustomItem { install: true, .. } => 300,
        }
    }

    pub fn progress_label(self) -> String {
        match self {
            Self::OpenDoor(d) => format!("Opening {}...", d.name()),
            Self::CloseDoor(d) => format!("Closing {}...", d.name()),
            Self::DetachDoor(d) => format!("Unbolting {}...", d.name()),
            Self::InstallDoor(d) => format!("Bolting New {}...", d.name()),
            Self::RemoveTyre(w) => format!("Unbolting {}...", w.name()),
            Self::MountTyre(w) => format!("Mounting Fresh {}...", w.name()),
            Self::MountAllTyres => String::from("Mounting All 4 Fresh Tires..."),
            Self::SetBulletproofTyres(true) => String::from("Fitting Bulletproof Kevlar Tires..."),
            Self::SetBulletproofTyres(false) => String::from("Installing Standard Street Tires..."),
            Self::RemoveWindow(w) => format!("Removing {}...", w.name()),
            Self::InstallWindow(w) => format!("Sealing New {}...", w.name()),
            Self::ServiceEngine => String::from("Rebuilding Engine & Changing Oil..."),
            Self::InstallForgedBlock => String::from("Dropping In Forged Engine Block..."),
            Self::InstallNitrousKit => String::from("Plumbing Nitrous Oxide (N2O) Kit..."),
            Self::SetDriftTyres(true) => String::from("Mounting Drift Slicks Compound..."),
            Self::SetDriftTyres(false) => String::from("Mounting Street Grip Compound..."),
            Self::InstallReinforcedSuspension => {
                String::from("Bolting Forged Suspension & Hubs...")
            }
            Self::InstallPerformanceExhaust => String::from("Welding Performance Exhaust Kit..."),
            Self::ServicePetrolTank => String::from("Patching Fuel Lines & Tank..."),
            Self::RepairBody => String::from("Pulling Dents & Welding Chassis..."),
            Self::WashVehicle => String::from("Washing & Waxing Bodywork..."),
            Self::FullOverhaul => String::from("Running Full Workshop Rebuild..."),
            Self::ApplyTuneStage(idx) => {
                format!("Tuning ECU: {}...", TuneStage::from_index(idx as usize).name)
            }
            Self::ApplyRespray(idx) => {
                format!("Spraying {}...", ResprayPreset::from_index(idx as usize).name)
            }
            Self::ToggleCustomItem { install: true, .. } => {
                String::from("Fitting Custom Vehicle Part...")
            }
            Self::ToggleCustomItem { install: false, .. } => {
                String::from("Removing Custom Vehicle Part...")
            }
        }
    }

    pub fn done_label(self) -> String {
        match self {
            Self::OpenDoor(d) => format!("Opened {}.", d.name()),
            Self::CloseDoor(d) => format!("Closed {}.", d.name()),
            Self::DetachDoor(d) => format!("Removed {}.", d.name()),
            Self::InstallDoor(d) => format!("Installed brand-new {}!", d.name()),
            Self::RemoveTyre(w) => format!("Removed {} and wheel.", w.name()),
            Self::MountTyre(w) => format!("Mounted fresh {}!", w.name()),
            Self::MountAllTyres => String::from("Mounted fresh tires on all wheels!"),
            Self::SetBulletproofTyres(true) => String::from("Bulletproof tires installed!"),
            Self::SetBulletproofTyres(false) => String::from("Standard street tires fitted."),
            Self::RemoveWindow(w) => format!("Removed {}.", w.name()),
            Self::InstallWindow(w) => format!("Installed new {}!", w.name()),
            Self::ServiceEngine => String::from("Engine rebuilt to 100%!"),
            Self::InstallForgedBlock => {
                String::from("Forged Engine Block installed (fireproof & zero degradation)!")
            }
            Self::InstallNitrousKit => String::from("Nitrous Oxide (N2O) Kit installed & filled 100%!"),
            Self::SetDriftTyres(true) => String::from("Drift Slicks mounted (reduced grip active)!"),
            Self::SetDriftTyres(false) => String::from("Street Performance Grip tires mounted!"),
            Self::InstallReinforcedSuspension => {
                String::from("Forged Suspension & unbreakable hubs installed!")
            }
            Self::InstallPerformanceExhaust => {
                String::from("Performance Exhaust & Top-Speed tune installed (+25%)!")
            }
            Self::ServicePetrolTank => String::from("Fuel tank & lines restored to 100%!"),
            Self::RepairBody => String::from("Chassis & bodywork repaired to 100%!"),
            Self::WashVehicle => String::from("Vehicle washed & detailed spotless!"),
            Self::FullOverhaul => String::from("Full workshop rebuild complete!"),
            Self::ApplyTuneStage(idx) => {
                let st = TuneStage::from_index(idx as usize);
                format!("Installed {} ({})!", st.name, st.detail)
            }
            Self::ApplyRespray(idx) => {
                format!("Resprayed {}!", ResprayPreset::from_index(idx as usize).name)
            }
            Self::ToggleCustomItem { install: true, .. } => {
                String::from("Installed custom part on vehicle!")
            }
            Self::ToggleCustomItem { install: false, .. } => {
                String::from("Removed custom part from vehicle.")
            }
        }
    }
}

/// Pair of context-sensitive walk-around prompts (`[E]`/`(X)` primary, `[G]`/`(LB)` secondary).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZonePrompts {
    pub primary_label: String,
    pub primary_op: MechanicOp,
    pub secondary_label: Option<String>,
    pub secondary_op: Option<MechanicOp>,
}

/// Selects the most natural primary & secondary walk-around mechanic actions for a zone.
pub fn prompts_for_zone(zone: VehiclePartZone, diag: &VehicleDiagnostics) -> ZonePrompts {
    match zone {
        VehiclePartZone::EngineBay => {
            let hood = DoorSlot::Hood;
            if diag.door_broken[hood.index()] {
                ZonePrompts {
                    primary_label: String::from("Install New Hood"),
                    primary_op: MechanicOp::InstallDoor(hood),
                    secondary_label: if diag.engine_pct() < 98 {
                        Some(format!("Rebuild Engine ({}%)", diag.engine_pct()))
                    } else {
                        None
                    },
                    secondary_op: if diag.engine_pct() < 98 {
                        Some(MechanicOp::ServiceEngine)
                    } else {
                        None
                    },
                }
            } else if !diag.door_open[hood.index()] && diag.door_exists[hood.index()] {
                if diag.engine_pct() < 95 {
                    ZonePrompts {
                        primary_label: format!("Pop Hood & Rebuild Engine ({}%)", diag.engine_pct()),
                        primary_op: MechanicOp::ServiceEngine,
                        secondary_label: Some(String::from("Open Hood")),
                        secondary_op: Some(MechanicOp::OpenDoor(hood)),
                    }
                } else {
                    ZonePrompts {
                        primary_label: String::from("Open Hood"),
                        primary_op: MechanicOp::OpenDoor(hood),
                        secondary_label: Some(String::from("Detach Hood")),
                        secondary_op: Some(MechanicOp::DetachDoor(hood)),
                    }
                }
            } else if diag.engine_pct() < 98 {
                ZonePrompts {
                    primary_label: format!("Rebuild Engine ({}%)", diag.engine_pct()),
                    primary_op: MechanicOp::ServiceEngine,
                    secondary_label: Some(String::from("Detach Hood")),
                    secondary_op: Some(MechanicOp::DetachDoor(hood)),
                }
            } else {
                ZonePrompts {
                    primary_label: String::from("Close Hood (Finish Mechanic Work)"),
                    primary_op: MechanicOp::CloseDoor(hood),
                    secondary_label: Some(String::from("Detach Hood")),
                    secondary_op: Some(MechanicOp::DetachDoor(hood)),
                }
            }
        }
        VehiclePartZone::Door(slot) => {
            if diag.door_broken[slot.index()] {
                ZonePrompts {
                    primary_label: format!("Install New {}", slot.short_name()),
                    primary_op: MechanicOp::InstallDoor(slot),
                    secondary_label: None,
                    secondary_op: None,
                }
            } else if diag.door_open[slot.index()] {
                ZonePrompts {
                    primary_label: format!("Detach {}", slot.short_name()),
                    primary_op: MechanicOp::DetachDoor(slot),
                    secondary_label: Some(format!("Close {}", slot.short_name())),
                    secondary_op: Some(MechanicOp::CloseDoor(slot)),
                }
            } else {
                ZonePrompts {
                    primary_label: format!("Open {}", slot.short_name()),
                    primary_op: MechanicOp::OpenDoor(slot),
                    secondary_label: Some(format!("Detach {}", slot.short_name())),
                    secondary_op: Some(MechanicOp::DetachDoor(slot)),
                }
            }
        }
        VehiclePartZone::Wheel(slot) => {
            if diag.tyre_burst[slot.index()] {
                ZonePrompts {
                    primary_label: format!("Mount Fresh {}", slot.short_name()),
                    primary_op: MechanicOp::MountTyre(slot),
                    secondary_label: if diag.burst_tyre_count() > 1 {
                        Some(String::from("Mount All Tires"))
                    } else {
                        None
                    },
                    secondary_op: if diag.burst_tyre_count() > 1 {
                        Some(MechanicOp::MountAllTyres)
                    } else {
                        None
                    },
                }
            } else {
                ZonePrompts {
                    primary_label: format!("Unbolt / Remove {}", slot.short_name()),
                    primary_op: MechanicOp::RemoveTyre(slot),
                    secondary_label: if !diag.bulletproof_tyres {
                        Some(String::from("Fit Bulletproof Tires"))
                    } else {
                        None
                    },
                    secondary_op: if !diag.bulletproof_tyres {
                        Some(MechanicOp::SetBulletproofTyres(true))
                    } else {
                        None
                    },
                }
            }
        }
        VehiclePartZone::Exhaust | VehiclePartZone::BodyExterior => {
            if diag.dirt > 0.12 {
                ZonePrompts {
                    primary_label: format!("Wash & Detail ({}% dirt)", diag.dirt_pct()),
                    primary_op: MechanicOp::WashVehicle,
                    secondary_label: if diag.body_pct() < 95 {
                        Some(format!("Repair Body ({}%)", diag.body_pct()))
                    } else {
                        Some(String::from("Full Overhaul"))
                    },
                    secondary_op: if diag.body_pct() < 95 {
                        Some(MechanicOp::RepairBody)
                    } else {
                        Some(MechanicOp::FullOverhaul)
                    },
                }
            } else if diag.body_pct() < 98 {
                ZonePrompts {
                    primary_label: format!("Repair Body ({}%)", diag.body_pct()),
                    primary_op: MechanicOp::RepairBody,
                    secondary_label: Some(String::from("Full Overhaul")),
                    secondary_op: Some(MechanicOp::FullOverhaul),
                }
            } else {
                ZonePrompts {
                    primary_label: String::from("Wash & Polish"),
                    primary_op: MechanicOp::WashVehicle,
                    secondary_label: Some(String::from("Full Overhaul")),
                    secondary_op: Some(MechanicOp::FullOverhaul),
                }
            }
        }
    }
}

/// Surgical state preservation plan used when installing a single door/panel or window.
///
/// Because RAGE's `SET_VEHICLE_FIXED` restores all missing doors, windows, tyres, and health at
/// once, this plan records every OTHER part's state so only the newly installed part is restored.
#[derive(Clone, Debug, PartialEq)]
pub struct SurgicalRestorePlan {
    pub keep_doors_broken: [bool; 6],
    pub keep_doors_open: [bool; 6],
    pub keep_wheels_removed: [bool; 4],
    pub keep_tyres_burst: [bool; 4],
    pub keep_tyres_on_rim: [bool; 4],
    pub keep_windows_missing: [bool; 4],
    pub restore_engine_hp: f32,
    pub restore_body_hp: f32,
    pub restore_petrol_hp: f32,
    pub restore_dirt: f32,
}

impl SurgicalRestorePlan {
    /// Only rebuild the vehicle for a detached fragment. A puncture
    /// alone is handled by the game's targeted tyre repair.
    pub fn for_wheels(diag: &VehicleDiagnostics, mounted: Option<WheelSlot>) -> Option<Self> {
        let mut plan = Self {
            keep_doors_broken: diag.door_broken,
            keep_doors_open: diag.door_open,
            keep_wheels_removed: diag.wheels_removed,
            keep_tyres_burst: diag.tyre_burst,
            keep_tyres_on_rim: diag.tyre_on_rim,
            keep_windows_missing: diag.window_intact.map(|intact| !intact),
            restore_engine_hp: diag.engine_hp,
            restore_body_hp: diag.body_hp,
            restore_petrol_hp: diag.petrol_hp,
            restore_dirt: diag.dirt,
        };
        let mut rebuild = false;
        for wheel in WheelSlot::ALL {
            if mounted.is_none() || mounted == Some(wheel) {
                let i = wheel.index();
                rebuild |= diag.wheels_removed[i];
                plan.keep_wheels_removed[i] = false;
                plan.keep_tyres_burst[i] = false;
                plan.keep_tyres_on_rim[i] = false;
            }
        }
        rebuild.then_some(plan)
    }

    /// Plans a surgical install of ONE door/panel (`installed_door`), keeping every other panel,
    /// tyre, window, engine/body wear, and dirt untouched.
    pub fn for_single_door_install(diag: &VehicleDiagnostics, installed_door: DoorSlot) -> Self {
        let mut keep_doors_broken = diag.door_broken;
        let mut keep_doors_open = diag.door_open;
        keep_doors_broken[installed_door.index()] = false;
        keep_doors_open[installed_door.index()] = false;

        let mut keep_windows_missing = [false; 4];
        for i in 0..4 {
            keep_windows_missing[i] = !diag.window_intact[i];
        }
        // A brand-new replacement side door comes with intact glass!
        if installed_door.index() < 4 {
            keep_windows_missing[installed_door.index()] = false;
        }

        Self {
            keep_doors_broken,
            keep_doors_open,
            keep_wheels_removed: diag.wheels_removed,
            keep_tyres_burst: diag.tyre_burst,
            keep_tyres_on_rim: diag.tyre_on_rim,
            keep_windows_missing,
            restore_engine_hp: diag.engine_hp,
            restore_body_hp: diag.body_hp,
            restore_petrol_hp: diag.petrol_hp,
            restore_dirt: diag.dirt,
        }
    }

    /// Plans a surgical install of ONE window (`installed_window`), keeping all missing doors,
    /// other missing windows, burst tyres, wear, and dirt untouched.
    pub fn for_single_window_install(
        diag: &VehicleDiagnostics,
        installed_window: WindowSlot,
    ) -> Self {
        let mut keep_windows_missing = [false; 4];
        for i in 0..4 {
            keep_windows_missing[i] = !diag.window_intact[i];
        }
        keep_windows_missing[installed_window.index()] = false;

        Self {
            keep_doors_broken: diag.door_broken,
            keep_doors_open: diag.door_open,
            keep_wheels_removed: diag.wheels_removed,
            keep_tyres_burst: diag.tyre_burst,
            keep_tyres_on_rim: diag.tyre_on_rim,
            keep_windows_missing,
            restore_engine_hp: diag.engine_hp,
            restore_body_hp: diag.body_hp,
            restore_petrol_hp: diag.petrol_hp,
            restore_dirt: diag.dirt,
        }
    }
}

/// Performance ECU / Turbo tuning stages (backed by verified `Vehicle::set_power_percent`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TuneStage {
    pub name: &'static str,
    pub detail: &'static str,
    pub power_pct: f32,
    pub price: u32,
}

pub const TUNE_STAGES: [TuneStage; 6] = [
    TuneStage {
        name: "Stock ECU",
        detail: "0% Factory",
        power_pct: 0.0,
        price: 0,
    },
    TuneStage {
        name: "Stage 1 Street",
        detail: "+15% Power",
        power_pct: 15.0,
        price: 350,
    },
    TuneStage {
        name: "Stage 2 Sport",
        detail: "+30% Power",
        power_pct: 30.0,
        price: 700,
    },
    TuneStage {
        name: "Stage 3 Race",
        detail: "+50% Power",
        power_pct: 50.0,
        price: 1_150,
    },
    TuneStage {
        name: "Stage 4 Twin-Turbo",
        detail: "+75% Power",
        power_pct: 75.0,
        price: 1_750,
    },
    TuneStage {
        name: "Stage 5 Drag",
        detail: "+100% Max Power",
        power_pct: 100.0,
        price: 2_400,
    },
];

impl TuneStage {
    pub const fn from_index(i: usize) -> Self {
        let idx = if i >= TUNE_STAGES.len() {
            TUNE_STAGES.len() - 1
        } else {
            i
        };
        TUNE_STAGES[idx]
    }

    pub fn closest_index(power_pct: f32) -> usize {
        let mut best = 0usize;
        let mut best_diff = f32::MAX;
        for (i, st) in TUNE_STAGES.iter().enumerate() {
            let d = (st.power_pct - power_pct).abs();
            if d < best_diff {
                best_diff = d;
                best = i;
            }
        }
        best
    }
}

/// Curated mechanic shop paint/tint presets (backed by `Vehicle::set_tint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResprayPreset {
    pub name: &'static str,
    pub rgb: (u8, u8, u8),
}

pub const RESPRAY_PRESETS: [ResprayPreset; 12] = [
    ResprayPreset {
        name: "Midnight Obsidian",
        rgb: (14, 16, 20),
    },
    ResprayPreset {
        name: "Pearl Glacier White",
        rgb: (242, 245, 250),
    },
    ResprayPreset {
        name: "Vice Neon Pink",
        rgb: (255, 56, 152),
    },
    ResprayPreset {
        name: "Electric Vice Cyan",
        rgb: (36, 224, 255),
    },
    ResprayPreset {
        name: "Corsa Racing Red",
        rgb: (212, 24, 34),
    },
    ResprayPreset {
        name: "Leonida Sunset Orange",
        rgb: (255, 112, 28),
    },
    ResprayPreset {
        name: "Acid Track Lime",
        rgb: (132, 238, 36),
    },
    ResprayPreset {
        name: "Deep Cobalt Metallic",
        rgb: (24, 78, 214),
    },
    ResprayPreset {
        name: "Championship Gold",
        rgb: (232, 184, 48),
    },
    ResprayPreset {
        name: "Stealth Graphite",
        rgb: (78, 84, 94),
    },
    ResprayPreset {
        name: "Royal Ultraviolet",
        rgb: (126, 44, 224),
    },
    ResprayPreset {
        name: "Emerald Street Green",
        rgb: (18, 158, 92),
    },
];

impl ResprayPreset {
    pub fn from_index(i: usize) -> Self {
        RESPRAY_PRESETS[i.min(RESPRAY_PRESETS.len() - 1)]
    }
}

/// Customer Work Order difficulty / damage tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobTier {
    QuickService,
    CollisionRepair,
    FullRestoration,
}

impl JobTier {
    pub const ALL: [JobTier; 3] = [
        JobTier::QuickService,
        JobTier::CollisionRepair,
        JobTier::FullRestoration,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::QuickService => "Quick Service",
            Self::CollisionRepair => "Collision Repair",
            Self::FullRestoration => "Full Restoration",
        }
    }

    pub const fn base_payout(self) -> u32 {
        match self {
            Self::QuickService => 850,
            Self::CollisionRepair => 1_750,
            Self::FullRestoration => 3_200,
        }
    }

    pub const fn target_engine_hp(self) -> f32 {
        match self {
            Self::QuickService => 620.0,
            Self::CollisionRepair => 420.0,
            Self::FullRestoration => 220.0,
        }
    }

    pub const fn target_body_hp(self) -> f32 {
        match self {
            Self::QuickService => 780.0,
            Self::CollisionRepair => 520.0,
            Self::FullRestoration => 300.0,
        }
    }

    pub const fn doors_to_break(self) -> &'static [DoorSlot] {
        match self {
            Self::QuickService => &[],
            Self::CollisionRepair => &[DoorSlot::FrontLeft, DoorSlot::Hood],
            Self::FullRestoration => &[
                DoorSlot::FrontLeft,
                DoorSlot::FrontRight,
                DoorSlot::Hood,
                DoorSlot::Trunk,
            ],
        }
    }

    pub const fn tyres_to_burst(self) -> &'static [WheelSlot] {
        match self {
            Self::QuickService => &[WheelSlot::FrontLeft],
            Self::CollisionRepair => &[WheelSlot::FrontLeft, WheelSlot::RearRight],
            Self::FullRestoration => &[
                WheelSlot::FrontLeft,
                WheelSlot::FrontRight,
                WheelSlot::RearLeft,
                WheelSlot::RearRight,
            ],
        }
    }

    pub const fn windows_to_remove(self) -> &'static [WindowSlot] {
        match self {
            Self::QuickService => &[],
            Self::CollisionRepair => &[WindowSlot::FrontRight],
            Self::FullRestoration => &[WindowSlot::FrontLeft, WindowSlot::FrontRight],
        }
    }

    pub const fn dirt_level(self) -> f32 {
        match self {
            Self::QuickService => 0.65,
            Self::CollisionRepair => 0.85,
            Self::FullRestoration => 1.0,
        }
    }

    /// Pool of popular GTA VI vehicle search terms for realistic customer jobs.
    pub const fn vehicle_queries(self) -> &'static [&'static str] {
        match self {
            Self::QuickService => &["blista", "futo", "dominator", "sultan", "buffalo", "sabre"],
            Self::CollisionRepair => &[
                "banshee",
                "comet",
                "coquette",
                "gauntlet",
                "ruiner",
                "elegy",
            ],
            Self::FullRestoration => &[
                "infernus",
                "cheetah",
                "turismo",
                "zentorno",
                "adder",
                "banshee",
            ],
        }
    }
}

/// Live progress snapshot of an active Customer Work Order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkOrderProgress {
    pub engine_ok: bool,
    pub body_ok: bool,
    pub doors_ok: bool,
    pub tyres_ok: bool,
    pub windows_ok: bool,
    pub wash_ok: bool,
    pub done_items: u8,
    pub total_items: u8,
}

impl WorkOrderProgress {
    pub fn evaluate(diag: &VehicleDiagnostics) -> Self {
        let engine_ok = diag.engine_pct() >= 95;
        let body_ok = diag.body_pct() >= 95;
        let doors_ok = diag.broken_door_count() == 0;
        let tyres_ok = diag.burst_tyre_count() == 0;
        let windows_ok = diag.broken_window_count() == 0;
        let wash_ok = diag.dirt <= 0.15;
        let done_items = u8::from(engine_ok)
            + u8::from(body_ok)
            + u8::from(doors_ok)
            + u8::from(tyres_ok)
            + u8::from(windows_ok)
            + u8::from(wash_ok);
        Self {
            engine_ok,
            body_ok,
            doors_ok,
            tyres_ok,
            windows_ok,
            wash_ok,
            done_items,
            total_items: 6,
        }
    }

    pub const fn is_complete(self) -> bool {
        self.done_items == self.total_items
    }

    pub const fn pct(self) -> u8 {
        ((self.done_items as u16 * 100) / self.total_items as u16) as u8
    }
}

/// Persistent Mechanic Career statistics stored in `g.store()`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CareerStats {
    pub jobs_completed: u32,
    pub parts_installed: u32,
    pub parts_removed: u32,
    pub total_earned: u64,
}

impl CareerStats {
    pub const fn rank_title(self) -> &'static str {
        let score = self.jobs_completed * 5 + self.parts_installed;
        if score >= 150 {
            "Vice City Legend"
        } else if score >= 80 {
            "Shop Foreman"
        } else if score >= 35 {
            "Master Technician"
        } else if score >= 12 {
            "Certified Mechanic"
        } else {
            "Shop Apprentice"
        }
    }
}

/// Renders an ASCII progress bar like `[######....] 60%` (100% drawable in VIper's HUD font).
pub fn format_progress_bar(progress_0_to_1: f32, width: usize) -> String {
    let clamped = progress_0_to_1.clamp(0.0, 1.0);
    let filled = ((clamped * width as f32) + 0.5) as usize;
    let filled = filled.min(width);
    let pct = ((clamped * 100.0) + 0.5) as u8;
    let mut s = String::with_capacity(width + 10);
    s.push('[');
    for i in 0..width {
        s.push(if i < filled { '#' } else { '-' });
    }
    s.push_str(&format!("] {pct}%"));
    s
}

/// Groups a flat list of `(item_hash, slot, installed)` vehicle custom items by unique slot id.
pub fn group_custom_slots(items: &[(u32, u32, bool)]) -> Vec<(u32, usize, usize)> {
    let mut slots: Vec<(u32, usize, usize)> = Vec::new();
    for &(_hash, slot, installed) in items {
        if let Some(entry) = slots.iter_mut().find(|e| e.0 == slot) {
            entry.1 += 1;
            if installed {
                entry.2 += 1;
            }
        } else {
            slots.push((slot, 1, usize::from(installed)));
        }
    }
    slots.sort_by_key(|e| e.0);
    slots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_basis() -> [Pt3; 3] {
        [
            Pt3::new(1.0, 0.0, 0.0),
            Pt3::new(0.0, 1.0, 0.0),
            Pt3::new(0.0, 0.0, 1.0),
        ]
    }

    #[test]
    fn config_clamps_out_of_range_and_nan() {
        let cfg = MechanicConfig {
            work_duration_ms: 50,
            prompt_radius_m: f32::NAN,
            ..Default::default()
        }
        .clamped();
        assert_eq!(cfg.work_duration_ms, WORK_DURATION_MIN_MS);
        assert_eq!(cfg.prompt_radius_m, PROMPT_RADIUS_DEFAULT_M);

        let high = MechanicConfig {
            work_duration_ms: 99_999,
            prompt_radius_m: 42.0,
            ..Default::default()
        }
        .clamped();
        assert_eq!(high.work_duration_ms, WORK_DURATION_MAX_MS);
        assert_eq!(high.prompt_radius_m, PROMPT_RADIUS_MAX_M);
    }

    #[test]
    fn sqrt_matches_exact_values() {
        assert!((sqrt_f32(9.0) - 3.0).abs() < 1e-4);
        assert!((sqrt_f32(2.0) - 1.4142135).abs() < 1e-4);
        assert_eq!(sqrt_f32(0.0), 0.0);
        assert_eq!(sqrt_f32(-4.0), 0.0);
    }

    #[test]
    fn resolves_engine_bay_when_standing_at_front_hood() {
        let diag = VehicleDiagnostics::default();
        let bones = VehicleBonePositions::default();
        let hit = resolve_closest_zone(
            Pt3::new(0.0, 2.3, 0.0),
            Pt3::ZERO,
            unit_basis(),
            &bones,
            &diag,
            2.6,
        )
        .expect("should hit engine bay");
        assert_eq!(hit.zone, VehiclePartZone::EngineBay);
    }

    #[test]
    fn resolves_front_left_wheel_using_real_bone_position() {
        let mut diag = VehicleDiagnostics::default();
        diag.tyre_burst[WheelSlot::FrontLeft.index()] = true;
        let mut bones = VehicleBonePositions::default();
        bones.wheels[WheelSlot::FrontLeft.index()] = Some(Pt3::new(-1.1, 1.4, 0.0));
        let hit = resolve_closest_zone(
            Pt3::new(-1.35, 1.45, 0.0),
            Pt3::ZERO,
            unit_basis(),
            &bones,
            &diag,
            2.6,
        )
        .expect("should hit FL wheel");
        assert_eq!(hit.zone, VehiclePartZone::Wheel(WheelSlot::FrontLeft));
    }

    #[test]
    fn resolves_driver_door_on_left_flank() {
        let diag = VehicleDiagnostics::default();
        let bones = VehicleBonePositions::default();
        let hit = resolve_closest_zone(
            Pt3::new(-1.4, 0.4, 0.1),
            Pt3::ZERO,
            unit_basis(),
            &bones,
            &diag,
            2.6,
        )
        .expect("should hit FL door");
        assert_eq!(hit.zone, VehiclePartZone::Door(DoorSlot::FrontLeft));
    }

    #[test]
    fn returns_none_when_far_from_vehicle() {
        let diag = VehicleDiagnostics::default();
        let bones = VehicleBonePositions::default();
        let hit = resolve_closest_zone(
            Pt3::new(15.0, 0.0, 0.0),
            Pt3::ZERO,
            unit_basis(),
            &bones,
            &diag,
            2.6,
        );
        assert!(hit.is_none());
    }

    #[test]
    fn prompts_adapt_to_broken_hood_and_damaged_engine() {
        let mut diag = VehicleDiagnostics::default();
        diag.door_broken[DoorSlot::Hood.index()] = true;
        diag.engine_hp = 450.0;
        let p = prompts_for_zone(VehiclePartZone::EngineBay, &diag);
        assert_eq!(p.primary_op, MechanicOp::InstallDoor(DoorSlot::Hood));
        assert_eq!(p.secondary_op, Some(MechanicOp::ServiceEngine));
    }

    #[test]
    fn prompts_adapt_to_burst_vs_intact_tire() {
        let mut diag = VehicleDiagnostics::default();
        let p_intact = prompts_for_zone(VehiclePartZone::Wheel(WheelSlot::RearLeft), &diag);
        assert_eq!(p_intact.primary_op, MechanicOp::RemoveTyre(WheelSlot::RearLeft));

        diag.tyre_burst[WheelSlot::RearLeft.index()] = true;
        let p_flat = prompts_for_zone(VehiclePartZone::Wheel(WheelSlot::RearLeft), &diag);
        assert_eq!(p_flat.primary_op, MechanicOp::MountTyre(WheelSlot::RearLeft));
    }

    #[test]
    fn refitting_one_wheel_preserves_other_fragments_and_punctures() {
        let mut d = VehicleDiagnostics::default();
        d.engine_hp = 401.0;
        d.door_broken[2] = true;
        d.window_intact[3] = false;
        d.tyre_burst[1] = true;
        assert!(SurgicalRestorePlan::for_wheels(&d, None).is_none());
        let mut parts = DetachedParts::default();
        parts.mark_tyre_removed(WheelSlot::FrontLeft);
        parts.mark_tyre_removed(WheelSlot::RearRight);
        d.merge_detached(&parts);
        let one = SurgicalRestorePlan::for_wheels(&d, Some(WheelSlot::RearRight)).unwrap();
        assert_eq!(one.keep_wheels_removed, [true, false, false, false]);
        assert_eq!(one.keep_tyres_burst, [true, true, false, false]);
        assert!(one.keep_doors_broken[2] && one.keep_windows_missing[3]);
        assert_eq!(one.restore_engine_hp, 401.0);
        let all = SurgicalRestorePlan::for_wheels(&d, None).unwrap();
        assert_eq!(all.keep_wheels_removed, [false; 4]);
        assert_eq!(all.keep_tyres_burst, [false; 4]);
        assert_eq!(SurgicalRestorePlan::for_single_door_install(&d, DoorSlot::Hood).keep_wheels_removed, d.wheels_removed);
        assert_eq!(SurgicalRestorePlan::for_single_window_install(&d, WindowSlot::FrontLeft).keep_wheels_removed, d.wheels_removed);
    }

    #[test]
    fn all_tire_jobs_use_the_resolvable_tire_family() {
        for op in [MechanicOp::MountAllTyres, MechanicOp::SetDriftTyres(true),
            MechanicOp::SetDriftTyres(false), MechanicOp::SetBulletproofTyres(true)] {
            assert_eq!(carry_spec_for_op(op).0.model_hash, 0x2e67_10b3_e217_b1a7);
        }
    }

    #[test]
    fn surgical_door_install_preserves_all_other_damage_and_removals() {
        let mut diag = VehicleDiagnostics::default();
        diag.door_broken[DoorSlot::FrontLeft.index()] = true;
        diag.door_broken[DoorSlot::Hood.index()] = true;
        diag.tyre_burst[WheelSlot::RearRight.index()] = true;
        diag.tyre_on_rim[WheelSlot::RearRight.index()] = true;
        diag.window_intact[WindowSlot::FrontLeft.index()] = false;
        diag.window_intact[WindowSlot::FrontRight.index()] = false;
        diag.engine_hp = 520.0;
        diag.body_hp = 640.0;
        diag.dirt = 0.7;

        let plan = SurgicalRestorePlan::for_single_door_install(&diag, DoorSlot::FrontLeft);
        // Installed FL door + its glass are restored:
        assert!(!plan.keep_doors_broken[DoorSlot::FrontLeft.index()]);
        assert!(!plan.keep_windows_missing[WindowSlot::FrontLeft.index()]);
        // Everything else stays untouched:
        assert!(plan.keep_doors_broken[DoorSlot::Hood.index()]);
        assert!(plan.keep_tyres_burst[WheelSlot::RearRight.index()]);
        assert!(plan.keep_tyres_on_rim[WheelSlot::RearRight.index()]);
        assert!(plan.keep_windows_missing[WindowSlot::FrontRight.index()]);
        assert_eq!(plan.restore_engine_hp, 520.0);
        assert_eq!(plan.restore_body_hp, 640.0);
        assert_eq!(plan.restore_dirt, 0.7);
    }

    #[test]
    fn work_order_progress_tracks_all_six_checklist_items() {
        let mut diag = VehicleDiagnostics::default();
        assert!(WorkOrderProgress::evaluate(&diag).is_complete());
        assert_eq!(WorkOrderProgress::evaluate(&diag).pct(), 100);

        diag.engine_hp = 400.0;
        diag.door_broken[DoorSlot::Hood.index()] = true;
        diag.tyre_burst[WheelSlot::FrontLeft.index()] = true;
        diag.dirt = 0.8;
        let p = WorkOrderProgress::evaluate(&diag);
        assert!(!p.is_complete());
        assert!(!p.engine_ok);
        assert!(!p.doors_ok);
        assert!(!p.tyres_ok);
        assert!(!p.wash_ok);
        assert!(p.body_ok);
        assert!(p.windows_ok);
        assert_eq!(p.done_items, 2);
    }

    #[test]
    fn career_rank_scales_with_jobs_and_parts() {
        let mut c = CareerStats::default();
        assert_eq!(c.rank_title(), "Shop Apprentice");
        c.parts_installed = 15;
        assert_eq!(c.rank_title(), "Certified Mechanic");
        c.jobs_completed = 6;
        assert_eq!(c.rank_title(), "Master Technician");
        c.jobs_completed = 15;
        assert_eq!(c.rank_title(), "Shop Foreman");
        c.jobs_completed = 30;
        assert_eq!(c.rank_title(), "Vice City Legend");
    }

    #[test]
    fn progress_bar_renders_clean_ascii() {
        assert_eq!(format_progress_bar(0.0, 10), "[----------] 0%");
        assert_eq!(format_progress_bar(0.5, 10), "[#####-----] 50%");
        assert_eq!(format_progress_bar(1.0, 10), "[##########] 100%");
    }

    #[test]
    fn custom_slot_grouping_counts_total_and_installed() {
        let items = [
            (0x1111, 20, true),
            (0x2222, 20, false),
            (0x3333, 5, false),
            (0x4444, 5, true),
        ];
        let grouped = group_custom_slots(&items);
        assert_eq!(grouped, alloc::vec![(5, 2, 1), (20, 2, 1)]);
    }

    #[test]
    fn tune_stage_closest_index_picks_nearest() {
        assert_eq!(TuneStage::closest_index(0.0), 0);
        assert_eq!(TuneStage::closest_index(16.0), 1);
        assert_eq!(TuneStage::closest_index(52.0), 3);
        assert_eq!(TuneStage::closest_index(100.0), 5);
    }

    #[test]
    fn surgical_window_install_preserves_broken_doors_and_tyres() {
        let mut diag = VehicleDiagnostics::default();
        diag.door_broken[DoorSlot::Trunk.index()] = true;
        diag.tyre_burst[WheelSlot::FrontRight.index()] = true;
        diag.window_intact[WindowSlot::FrontLeft.index()] = false;
        diag.window_intact[WindowSlot::FrontRight.index()] = false;

        let plan = SurgicalRestorePlan::for_single_window_install(&diag, WindowSlot::FrontLeft);
        assert!(!plan.keep_windows_missing[WindowSlot::FrontLeft.index()]);
        assert!(plan.keep_windows_missing[WindowSlot::FrontRight.index()]);
        assert!(plan.keep_doors_broken[DoorSlot::Trunk.index()]);
        assert!(plan.keep_tyres_burst[WheelSlot::FrontRight.index()]);
    }

    #[test]
    fn exhaust_zone_suggests_wash_when_dirty_and_body_when_damaged() {
        let mut diag = VehicleDiagnostics::default();
        diag.dirt = 0.75;
        let p = prompts_for_zone(VehiclePartZone::Exhaust, &diag);
        assert_eq!(p.primary_op, MechanicOp::WashVehicle);

        diag.dirt = 0.0;
        diag.body_hp = 550.0;
        let p2 = prompts_for_zone(VehiclePartZone::Exhaust, &diag);
        assert_eq!(p2.primary_op, MechanicOp::RepairBody);
    }

    #[test]
    fn overall_condition_penalizes_missing_parts_and_dirt() {
        let mint = VehicleDiagnostics::default();
        assert_eq!(mint.overall_condition_pct(), 100);

        let mut beat = VehicleDiagnostics::default();
        beat.engine_hp = 400.0;
        beat.body_hp = 500.0;
        beat.door_broken[DoorSlot::Hood.index()] = true;
        beat.tyre_burst[WheelSlot::FrontLeft.index()] = true;
        beat.dirt = 1.0;
        assert!(beat.overall_condition_pct() < 30);
    }

    #[test]
    fn crouch_duration_is_always_strictly_bounded_and_positive() {
        assert_eq!(bounded_crouch_ms(0), 500);
        assert_eq!(bounded_crouch_ms(2_500), 2_500);
        assert_eq!(bounded_crouch_ms(10_000), 3_500);
        assert!(bounded_crouch_ms(u32::MAX) > 0);
    }

    #[test]
    fn off_duty_always_blocks_prompts_and_work() {
        let ocean = MECHANIC_GARAGES[0].pos();
        assert_eq!(evaluate_duty_gate(false, true, ocean), DutyGate::OffDuty);
        assert_eq!(evaluate_duty_gate(false, false, ocean), DutyGate::OffDuty);
    }

    #[test]
    fn garage_only_mode_requires_being_inside_a_verified_leonida_garage() {
        let ocean = MECHANIC_GARAGES[0].pos();
        assert_eq!(evaluate_duty_gate(true, true, ocean), DutyGate::Allowed);
        let inside_lot = Pt3::new(ocean.x + 15.0, ocean.y - 10.0, ocean.z);
        assert_eq!(evaluate_duty_gate(true, true, inside_lot), DutyGate::Allowed);

        let far_street = Pt3::new(ocean.x + 250.0, ocean.y, ocean.z);
        match evaluate_duty_gate(true, true, far_street) {
            DutyGate::OutsideGarage { nearest_idx, dist_m, .. } => {
                assert_eq!(nearest_idx, 0);
                assert!(dist_m > 200.0);
            }
            other => panic!("expected OutsideGarage, got {other:?}"),
        }
    }

    #[test]
    fn work_anywhere_allows_on_duty_work_outside_garages() {
        let middle_of_nowhere = Pt3::new(0.0, 0.0, 5.0);
        assert_eq!(
            evaluate_duty_gate(true, false, middle_of_nowhere),
            DutyGate::Allowed
        );
    }

    #[test]
    fn cancel_never_clears_tasks_when_player_is_seated_in_vehicle() {
        assert!(!should_clear_tasks_on_cancel(true, true));
        assert!(!should_clear_tasks_on_cancel(false, true));
        assert!(!should_clear_tasks_on_cancel(false, false));
        assert!(should_clear_tasks_on_cancel(true, false));
    }

    #[test]
    fn vehicle_settle_guard_blocks_newly_spawned_or_moving_vehicles() {
        // Seated in vehicle -> always blocked.
        assert!(!vehicle_ready_for_mechanic(true, 10_000, 0, Some(1_000), 0.0));
        // Just exited a vehicle (< 1000ms ago) -> blocked.
        assert!(!vehicle_ready_for_mechanic(false, 5_500, 5_000, Some(1_000), 0.0));
        // Brand-new spawned vehicle (< 1000ms since first seen) -> blocked.
        assert!(!vehicle_ready_for_mechanic(false, 10_400, 0, Some(10_000), 0.0));
        // Moving vehicle -> blocked.
        assert!(!vehicle_ready_for_mechanic(false, 15_000, 0, Some(10_000), 1.5));
        // On foot, exited > 1s ago, vehicle seen stationary > 1s -> allowed!
        assert!(vehicle_ready_for_mechanic(false, 15_000, 5_000, Some(10_000), 0.1));
    }

    #[test]
    fn all_32_leonida_garages_have_valid_finite_coordinates() {
        assert_eq!(MECHANIC_GARAGES.len(), 32);
        for g in MECHANIC_GARAGES {
            assert!(!g.name.is_empty());
            assert!(g.x.is_finite() && g.y.is_finite() && g.z.is_finite());
        }
        let sorted = garages_sorted_by_distance(MECHANIC_GARAGES[0].pos());
        assert_eq!(sorted.len(), 32);
        assert_eq!(sorted[0].0, 0);
        assert!(sorted[0].2 < 0.01);
        assert_eq!(format_distance_m(18.2), "18m");
        assert_eq!(format_distance_m(1450.0), "1.5km");
    }

    #[test]
    fn grayson_pay_n_spray_matches_player_reported_coordinates() {
        // Exact player log coordinates at Pay 'n' Spray - Grayson: (-5747.3, 6638.9, 14.7)
        let hit = active_garage(Pt3::new(-5747.3, 6638.9, 14.7))
            .expect("Grayson Pay 'n' Spray must match player coordinates");
        assert_eq!(hit.1.name, "Pay 'n' Spray - Grayson");
        assert!(hit.2 < 2.5, "expected < 2.5m from Grayson shop, got {}", hit.2);
    }

    #[test]
    fn hood_up_auto_mechanic_mode_activates_when_hood_is_open_and_yields_when_closed() {
        let street = Pt3::new(0.0, 0.0, 5.0);
        // Off duty + hood closed -> OffDuty (no prompts/work)
        assert_eq!(
            evaluate_vehicle_mechanic_gate(false, true, false, false, street),
            DutyGate::OffDuty
        );
        // Off duty + hood_auto_mode ON + hood open -> Allowed automatically!
        assert_eq!(
            evaluate_vehicle_mechanic_gate(false, true, false, true, street),
            DutyGate::Allowed
        );
        // Garage Only ON + street + hood open -> OutsideGarage
        assert!(matches!(
            evaluate_vehicle_mechanic_gate(false, true, true, true, street),
            DutyGate::OutsideGarage { .. }
        ));
        // Garage Only ON + inside Grayson Pay 'n' Spray + hood open -> Allowed!
        assert_eq!(
            evaluate_vehicle_mechanic_gate(
                false,
                true,
                true,
                true,
                Pt3::new(-5747.3, 6638.9, 14.7)
            ),
            DutyGate::Allowed
        );
    }

    #[test]
    fn front_hood_proximity_matches_nose_and_ignores_side_doors() {
        let basis = unit_basis();
        // Standing right in front of hood -> true
        assert!(is_standing_at_front_hood(
            Pt3::new(0.0, 2.4, 0.0),
            Pt3::ZERO,
            basis,
            2.6
        ));
        assert!(is_standing_at_front_hood(
            Pt3::new(-0.7, 2.1, 0.0),
            Pt3::ZERO,
            basis,
            2.6
        ));
        // Standing at driver or passenger door -> false (never triggers when getting in/out of car!)
        assert!(!is_standing_at_front_hood(
            Pt3::new(-1.3, 0.2, 0.0),
            Pt3::ZERO,
            basis,
            2.6
        ));
        assert!(!is_standing_at_front_hood(
            Pt3::new(1.3, 0.2, 0.0),
            Pt3::ZERO,
            basis,
            2.6
        ));
        // Standing behind trunk -> false
        assert!(!is_standing_at_front_hood(
            Pt3::new(0.0, -2.5, 0.0),
            Pt3::ZERO,
            basis,
            2.6
        ));
    }

    #[test]
    fn detached_part_persists_across_hood_close_reopen_and_drifted_bone() {
        let mut tracked = DetachedParts::default();
        tracked.mark_door_detached(DoorSlot::FrontLeft);
        tracked.mark_tyre_removed(WheelSlot::RearRight);

        // Simulate live native returning false after hood close/reopen + broken bone 12m away.
        let mut diag = VehicleDiagnostics::default();
        diag.door_exists[DoorSlot::FrontLeft.index()] = false;
        diag.door_broken[DoorSlot::FrontLeft.index()] = false;
        diag.merge_detached(&tracked);

        assert!(diag.door_broken[DoorSlot::FrontLeft.index()]);
        assert!(diag.door_exists[DoorSlot::FrontLeft.index()]);
        assert!(diag.tyre_burst[WheelSlot::RearRight.index()]);

        let mut bones = VehicleBonePositions::default();
        bones.doors[DoorSlot::FrontLeft.index()] = Some(Pt3::new(12.0, 0.0, 0.0)); // dropped 12m away!
        let hit = resolve_closest_zone(
            Pt3::new(-1.35, 0.35, 0.1),
            Pt3::ZERO,
            unit_basis(),
            &bones,
            &diag,
            2.6,
        )
        .expect("broken door reinstall zone must still resolve at doorway");
        assert_eq!(hit.zone, VehiclePartZone::Door(DoorSlot::FrontLeft));

        let p = prompts_for_zone(hit.zone, &diag);
        assert_eq!(p.primary_op, MechanicOp::InstallDoor(DoorSlot::FrontLeft));

        // Installing clears only that slot.
        tracked.mark_door_installed(DoorSlot::FrontLeft);
        assert!(!tracked.doors[DoorSlot::FrontLeft.index()]);
        assert!(tracked.tyres[WheelSlot::RearRight.index()]);
    }

    #[test]
    fn verified_carry_props_map_every_part_operation_cleanly() {
        let (door_prop, door_zone) = carry_spec_for_op(MechanicOp::InstallDoor(DoorSlot::FrontLeft));
        assert_eq!(door_prop.model_hash, PROP_CAR_DOOR.model_hash);
        assert_eq!(door_zone, VehiclePartZone::Door(DoorSlot::FrontLeft));

        let (hood_prop, hood_zone) = carry_spec_for_op(MechanicOp::InstallDoor(DoorSlot::Hood));
        assert_eq!(hood_prop.model_hash, PROP_CAR_BODY_PANEL.model_hash);
        assert_eq!(hood_zone, VehiclePartZone::EngineBay);

        let (tire_prop, tire_zone) = carry_spec_for_op(MechanicOp::MountTyre(WheelSlot::FrontRight));
        assert_eq!(tire_prop.model_hash, PROP_TYRE_NEW.model_hash);
        assert_eq!(tire_zone, VehiclePartZone::Wheel(WheelSlot::FrontRight));

        let (eng_prop, _) = carry_spec_for_op(MechanicOp::ServiceEngine);
        assert_eq!(eng_prop.model_hash, PROP_ENGINE_BLOCK.model_hash);
    }

    #[test]
    fn mechanical_and_performance_bone_upgrades_have_props_costs_and_labels() {
        let ops = [
            (
                MechanicOp::InstallForgedBlock,
                PROP_ENGINE_BLOCK.model_hash,
                VehiclePartZone::EngineBay,
            ),
            (
                MechanicOp::InstallNitrousKit,
                PROP_CAR_BATTERY.model_hash,
                VehiclePartZone::EngineBay,
            ),
            (
                MechanicOp::SetDriftTyres(true),
                PROP_TYRE_NEW.model_hash,
                VehiclePartZone::Wheel(WheelSlot::FrontLeft),
            ),
            (
                MechanicOp::InstallReinforcedSuspension,
                PROP_CAR_BUMPER.model_hash,
                VehiclePartZone::Wheel(WheelSlot::FrontLeft),
            ),
            (
                MechanicOp::InstallPerformanceExhaust,
                PROP_CAR_EXHAUST.model_hash,
                VehiclePartZone::Exhaust,
            ),
        ];
        for (op, expected_hash, expected_zone) in ops {
            let (prop, zone) = carry_spec_for_op(op);
            assert_eq!(prop.model_hash, expected_hash);
            assert_eq!(zone, expected_zone);
            assert!(!op.is_instant());
            assert!(op.part_cost() > 0);
            assert!(!op.progress_label().is_empty());
            assert!(!op.done_label().is_empty());
            assert!(!carry_part_label(op).is_empty());
        }
    }

    #[test]
    fn menu_watch_blocks_while_open_and_for_settle_window_after_any_menu_closes() {
        let mut w = MenuWatch::default();
        // Fresh load: no menu ever seen -> scanning allowed.
        assert!(w.world_scan_allowed(10_000));
        assert_eq!(w.observe(false, 10_000), None);

        // Trainer menu opens -> fully passive.
        assert_eq!(w.observe(true, 11_000), Some(MenuEdge::Opened));
        assert!(!w.world_scan_allowed(11_000));
        assert_eq!(w.observe(true, 11_350), None);
        assert!(!w.world_scan_allowed(20_000));

        // Menu closes (vehicle spawned + player warped right now) -> still passive for the window.
        assert_eq!(w.observe(false, 21_000), Some(MenuEdge::Closed));
        assert_eq!(w.last_close_ms, 21_000);
        assert!(!w.world_scan_allowed(21_000));
        assert!(!w.world_scan_allowed(21_000 + ANY_MENU_SETTLE_MS - 1));
        assert!(w.world_scan_allowed(21_000 + ANY_MENU_SETTLE_MS));

        // Re-opening restarts the passive state immediately.
        assert_eq!(w.observe(true, 30_000), Some(MenuEdge::Opened));
        assert!(!w.world_scan_allowed(40_000));
    }

    #[test]
    fn menu_watch_close_at_time_zero_still_starts_window() {
        let mut w = MenuWatch::default();
        assert_eq!(w.observe(true, 0), Some(MenuEdge::Opened));
        assert_eq!(w.observe(false, 0), Some(MenuEdge::Closed));
        assert_eq!(w.last_close_ms, 1);
        assert!(!w.world_scan_allowed(500));
        assert!(w.world_scan_allowed(1 + ANY_MENU_SETTLE_MS));
    }

    #[test]
    fn menu_watch_note_closed_covers_closes_the_heartbeat_never_saw() {
        let mut w = MenuWatch::default();
        w.note_closed(5_000);
        assert!(!w.open);
        assert!(!w.world_scan_allowed(5_100));
        assert!(w.world_scan_allowed(5_000 + ANY_MENU_SETTLE_MS));
        // A later heartbeat reading "closed" is not a new edge and keeps the same window.
        assert_eq!(w.observe(false, 5_200), None);
        assert_eq!(w.last_close_ms, 5_000);
        // note_closed never moves the window backwards.
        w.note_closed(4_000);
        assert_eq!(w.last_close_ms, 5_000);
    }

    #[test]
    fn edge_latch_reports_first_value_and_changes_only() {
        let mut l = EdgeLatch::default();
        assert_eq!(l.observe(false), Some(false));
        assert_eq!(l.observe(false), None);
        assert_eq!(l.observe(true), Some(true));
        assert_eq!(l.observe(true), None);
        assert_eq!(l.observe(false), Some(false));
    }
}
