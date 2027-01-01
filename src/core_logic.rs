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

/// Persistent user workshop settings (synced with `viper_interactive_mechanic.ui.html`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MechanicConfig {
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

/// Strictly bounded crouch duration in ms (NEVER `-1`, always `500..=3500`) so a crouch posture
/// can never get stuck indefinitely.
pub fn bounded_crouch_ms(work_duration_ms: u32) -> i32 {
    work_duration_ms.clamp(500, 3_500) as i32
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
    let engine_pt = bones
        .engine
        .filter(|p| p.is_nonzero())
        .or_else(|| bones.doors[DoorSlot::Hood.index()].filter(|p| p.is_nonzero()))
        .unwrap_or_else(|| world_from_local(veh_pos, basis, (0.0, 2.0, 0.35)));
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
        let pt = bones.doors[slot.index()]
            .filter(|p| p.is_nonzero())
            .unwrap_or_else(|| world_from_local(veh_pos, basis, slot.local_fallback()));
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
            let pt = bones.wheels[slot.index()]
                .filter(|p| p.is_nonzero())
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
            tyre_burst: [false; 4],
            tyre_on_rim: [false; 4],
            window_intact: [true; 4],
            left_headlight_damaged: false,
            right_headlight_damaged: false,
        }
    }
}

impl VehicleDiagnostics {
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
            Self::ServiceEngine | Self::ServicePetrolTank => WorkAnimKind::InspectEngine,
            Self::DetachDoor(_)
            | Self::InstallDoor(_)
            | Self::RemoveWindow(_)
            | Self::InstallWindow(_)
            | Self::RepairBody => WorkAnimKind::WeldPanel,
            Self::RemoveTyre(_)
            | Self::MountTyre(_)
            | Self::MountAllTyres
            | Self::SetBulletproofTyres(_) => WorkAnimKind::TireWork,
            Self::WashVehicle | Self::ApplyRespray(_) => WorkAnimKind::WashBuff,
            Self::ApplyTuneStage(_)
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
            Self::RemoveTyre(w) => format!("Unbolted {} down to the rim.", w.name()),
            Self::MountTyre(w) => format!("Mounted fresh {}!", w.name()),
            Self::MountAllTyres => String::from("Mounted fresh tires on all wheels!"),
            Self::SetBulletproofTyres(true) => String::from("Bulletproof tires installed!"),
            Self::SetBulletproofTyres(false) => String::from("Standard street tires fitted."),
            Self::RemoveWindow(w) => format!("Removed {}.", w.name()),
            Self::InstallWindow(w) => format!("Installed new {}!", w.name()),
            Self::ServiceEngine => String::from("Engine rebuilt to 100%!"),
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
                    primary_label: String::from("Close Hood"),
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
    pub keep_tyres_burst: [bool; 4],
    pub keep_tyres_on_rim: [bool; 4],
    pub keep_windows_missing: [bool; 4],
    pub restore_engine_hp: f32,
    pub restore_body_hp: f32,
    pub restore_petrol_hp: f32,
    pub restore_dirt: f32,
}

impl SurgicalRestorePlan {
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
}
