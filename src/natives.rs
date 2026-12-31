//! 100% disassembly-verified GTA VI `1.0.2.1` (`game_scarlett_master.exe`) native bridge for
//! Interactive Mechanic.
//!
//! Every hash and argument layout below was verified directly against `profiles/natives.1.0.2.1.json`
//! and `game_scarlett_master.exe` native handler disassembly + VIper SDK (`crates/viper`).

use viper::commands::Args;
use viper::{Door, Game, ScriptHandle, Vehicle, Wheel};
use viper_rt::hash::joaat;

use crate::core_logic::{
    DoorSlot, Pt3, SurgicalRestorePlan, VehicleBonePositions, VehicleDiagnostics, WheelSlot,
    WindowSlot, WorkAnimKind,
};

// =================================================================================================
// Verified GTA VI 1.0.2.1 Native Hashes & Signatures
// =================================================================================================

/// `(Handle entity, u32 boneNameHash) -> i32` (`crSkeleton::ConvertBoneIdToIndex`, RVA `0x03C09B00`).
const NATIVE_GET_ENTITY_BONE_INDEX_BY_NAME: u64 = 0x3893_EDB1_4535_7016;
/// `(Handle entity, i32 boneIndex) -> Vec3` (2 result slots, RVA `0x03C0CCF0`).
const NATIVE_GET_WORLD_POSITION_OF_ENTITY_BONE: u64 = 0xCB97_E35A_7D30_5AF1;

/// `(Handle veh, i32 door) -> bool` (RVA `0x04A80EF0`).
const NATIVE_DOES_VEHICLE_HAVE_DOOR: u64 = 0x668E_1BDB_C2DA_5019;
/// `(Handle veh, i32 door) -> bool` (RVA `0x04A89F20`).
const NATIVE_IS_VEHICLE_DOOR_BROKEN: u64 = 0xFD52_CBFD_1686_44A9;
/// `(Handle veh, i32 door) -> bool` (RVA `0x04A89F80`).
const NATIVE_IS_VEHICLE_DOOR_DAMAGED: u64 = 0x1CCF_9BB8_A965_3CFA;
/// `(Handle veh, i32 door, bool loose, bool instant) -> void` (RVA `0x04A92E20`).
const NATIVE_SET_VEHICLE_DOOR_OPEN: u64 = 0x5B98_DBED_AAF3_1C6D;
/// `(Handle veh, i32 door, bool instant) -> void` (RVA `0x04A92E90`).
const NATIVE_SET_VEHICLE_DOOR_SHUT: u64 = 0xE02F_15F6_95C3_DB46;
/// `(Handle veh, i32 door, bool deleteDoor) -> void` (RVA `0x04A92BC0`).
const NATIVE_SET_VEHICLE_DOOR_BROKEN: u64 = 0x5E39_287F_6999_30DF;
/// `(Handle veh, i32 door, bool allowed) -> void` (RVA `0x04A8F100`).
const NATIVE_SET_DOOR_ALLOWED_TO_BE_BROKEN_OFF: u64 = 0xBDD0_7FB3_F7E0_4629;
/// `(Handle veh, bool instant) -> void` (RVA `0x04A93040`).
const NATIVE_SET_VEHICLE_DOORS_SHUT: u64 = 0xA4EE_0DA5_5B00_329B;

/// `(Handle veh) -> f32` (RVA `0x04A865D0`).
const NATIVE_GET_VEHICLE_ENGINE_HEALTH: u64 = 0xBC4D_DF7E_6F24_0053;
/// `(Handle veh, f32 health) -> void` (RVA `0x04A93100`).
const NATIVE_SET_VEHICLE_ENGINE_HEALTH: u64 = 0x74B9_AB10_7423_A466;
/// `(Handle veh) -> f32` (RVA `0x04A86150`).
const NATIVE_GET_VEHICLE_BODY_HEALTH: u64 = 0x81CC_3E91_BDEE_C47A;
/// `(Handle veh, f32 health) -> void` (RVA `0x04A91FD0`).
const NATIVE_SET_VEHICLE_BODY_HEALTH: u64 = 0x0D73_985F_AA33_551B;
/// `(Handle veh) -> f32` (RVA `0x04A87020`).
const NATIVE_GET_VEHICLE_PETROL_TANK_HEALTH: u64 = 0x92AF_6741_E1A5_64CA;
/// `(Handle veh, f32 health) -> void` (RVA `0x04A94170`).
const NATIVE_SET_VEHICLE_PETROL_TANK_HEALTH: u64 = 0x1C41_36B3_954D_6E71;
/// `(Handle veh) -> void` (RVA `0x04A93300`).
const NATIVE_SET_VEHICLE_FIXED: u64 = 0x562E_51A9_867E_ED7D;
/// `(Handle veh, bool checkFire, bool) -> bool` (RVA `0x04A89B90`).
const NATIVE_IS_VEHICLE_DRIVEABLE: u64 = 0xF09D_8C86_4792_D64E;

/// `(Handle veh, i32 window) -> bool` (RVA `0x04A8ABD0`).
const NATIVE_IS_VEHICLE_WINDOW_INTACT: u64 = 0xC1FA_4ED3_F186_EF59;
/// `(Handle veh, i32 window) -> void` (RVA `0x04A8D2D0`).
const NATIVE_REMOVE_VEHICLE_WINDOW: u64 = 0xEA0D_220E_8BA0_EA5D;
/// `(Handle veh, i32 window) -> void` (RVA `0x04A8DA70`).
const NATIVE_ROLL_DOWN_WINDOW: u64 = 0x295C_2A6C_00FD_3840;
/// `(Handle veh, i32 window) -> void` (RVA `0x04A8DB30`).
const NATIVE_ROLL_UP_WINDOW: u64 = 0xDA11_EA31_D6B9_4BA3;

/// `(Handle veh) -> bool` (RVA `0x04A838A0`).
const NATIVE_GET_IS_LEFT_HEADLIGHT_DAMAGED: u64 = 0x91C3_DD27_4DB2_3C2B;
/// `(Handle veh) -> bool` (RVA `0x04A83900`).
const NATIVE_GET_IS_RIGHT_HEADLIGHT_DAMAGED: u64 = 0xBC95_6B2B_F731_79A5;

/// `(Handle veh, i32 lockStatus) -> void` (1 = unlocked).
const NATIVE_SET_VEHICLE_DOORS_LOCKED: u64 = 0xF8A2_AA26_6908_7595;
/// `(Handle veh, bool) -> void`: clears immobiliser bit 13 when `false`.
const NATIVE_CLEAR_IMMOBILISER_A: u64 = 0xE0EF_4FFB_6A7C_23C7;
/// `(Handle veh, bool) -> void`: clears immobiliser bit 12 when `false`.
const NATIVE_CLEAR_IMMOBILISER_B: u64 = 0xEF71_85CF_3B34_C7C6;

/// `(Handle ped, u32 scenarioHash, i32 timeToLeaveMs, bool playIntroClip, u32, f32 heading, bool)`
/// Verified in VIper Trainer (`char_extras.rs`).
const NATIVE_TASK_START_SCENARIO_IN_PLACE_HASH: u64 = 0xEDD6_EAB0_ADB4_ABC9;
/// `(Handle ped, bool, bool)` — Verified in VIper Trainer (`char_extras.rs`).
const NATIVE_CLEAR_PED_TASKS_IMMEDIATELY: u64 = 0x834C_DF67_555C_B075;

// =================================================================================================
// Verified GTA VI 1.0.2.1 Mechanic Scenario Hashes (from GTA VI Scenario Catalog)
// =================================================================================================

/// `Vehicle: Interact Car Inspectengine`
pub const SCENARIO_INSPECT_ENGINE: u32 = 0x1AAD_BD34;
/// `Kneel: Weld Ground`
pub const SCENARIO_WELD_PANEL: u32 = 0xF496_7BF8;
/// `Vehicle: Exterior Car Clean Rims`
pub const SCENARIO_TIRE_WORK: u32 = 0x26DF_0A58;
/// `Vehicle: Exterior Car Buff Hood Withrag`
pub const SCENARIO_WASH_BUFF: u32 = 0x9B61_598C;
/// `Squat: Browse Toolbox`
pub const SCENARIO_TOOLBOX_TUNE: u32 = 0x14EF_9BBA;

pub fn scenario_hash_for(kind: WorkAnimKind) -> Option<u32> {
    match kind {
        WorkAnimKind::QuickToggle => None,
        WorkAnimKind::InspectEngine => Some(SCENARIO_INSPECT_ENGINE),
        WorkAnimKind::WeldPanel => Some(SCENARIO_WELD_PANEL),
        WorkAnimKind::TireWork => Some(SCENARIO_TIRE_WORK),
        WorkAnimKind::WashBuff => Some(SCENARIO_WASH_BUFF),
        WorkAnimKind::ToolboxTune => Some(SCENARIO_TOOLBOX_TUNE),
    }
}

pub fn door_to_sdk(slot: DoorSlot) -> Door {
    match slot {
        DoorSlot::FrontLeft => Door::FrontLeft,
        DoorSlot::FrontRight => Door::FrontRight,
        DoorSlot::RearLeft => Door::RearLeft,
        DoorSlot::RearRight => Door::RearRight,
        DoorSlot::Hood => Door::Hood,
        DoorSlot::Trunk => Door::Trunk,
    }
}

pub fn wheel_to_sdk(slot: WheelSlot) -> Wheel {
    match slot {
        WheelSlot::FrontLeft => Wheel::FrontLeft,
        WheelSlot::FrontRight => Wheel::FrontRight,
        WheelSlot::RearLeft => Wheel::RearLeft,
        WheelSlot::RearRight => Wheel::RearRight,
    }
}

// =================================================================================================
// Bone World Position Queries
// =================================================================================================

pub fn bone_world_pos(g: &Game<'_>, h: ScriptHandle, bone_name: &str) -> Option<Pt3> {
    let bone_hash = joaat(bone_name);
    let mut a = Args::new();
    a.handle(h).u32(bone_hash);
    // SAFETY: ENTITY::GET_ENTITY_BONE_INDEX_BY_NAME(Handle, u32) -> i32
    let idx = unsafe { g.call_by_hash(NATIVE_GET_ENTITY_BONE_INDEX_BY_NAME, &a, 1) }?.i32();
    if idx < 0 {
        return None;
    }
    let mut b = Args::new();
    b.handle(h).i32(idx);
    // SAFETY: ENTITY::GET_WORLD_POSITION_OF_ENTITY_BONE(Handle, i32) -> Vec3 (2 slots)
    let v = unsafe { g.call_by_hash(NATIVE_GET_WORLD_POSITION_OF_ENTITY_BONE, &b, 2) }?.vec3();
    let pt = Pt3::new(v.x, v.y, v.z);
    pt.is_nonzero().then_some(pt)
}

pub fn sample_vehicle_bones(g: &Game<'_>, h: ScriptHandle) -> VehicleBonePositions {
    let mut out = VehicleBonePositions {
        engine: bone_world_pos(g, h, "engine").or_else(|| bone_world_pos(g, h, "bonnet")),
        exhaust: bone_world_pos(g, h, "exhaust"),
        ..Default::default()
    };
    for slot in DoorSlot::ALL {
        out.doors[slot.index()] = bone_world_pos(g, h, slot.bone_name());
    }
    for slot in WheelSlot::ALL {
        out.wheels[slot.index()] = bone_world_pos(g, h, slot.bone_name());
    }
    out
}

// =================================================================================================
// Vehicle Door, Health, Window & Repair Wrappers
// =================================================================================================

pub fn does_door_exist(g: &Game<'_>, h: ScriptHandle, slot: DoorSlot) -> bool {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index());
    // SAFETY: VEHICLE::_DOES_VEHICLE_HAVE_DOOR(Handle, i32) -> bool
    unsafe { g.call_by_hash(NATIVE_DOES_VEHICLE_HAVE_DOOR, &a, 1) }.is_some_and(|r| r.bool())
}

pub fn is_door_broken(g: &Game<'_>, h: ScriptHandle, slot: DoorSlot) -> bool {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index());
    // SAFETY: VEHICLE::_IS_VEHICLE_DOOR_BROKEN(Handle, i32) -> bool
    let broken =
        unsafe { g.call_by_hash(NATIVE_IS_VEHICLE_DOOR_BROKEN, &a, 1) }.is_some_and(|r| r.bool());
    if broken {
        return true;
    }
    // SAFETY: VEHICLE::IS_VEHICLE_DOOR_DAMAGED(Handle, i32) -> bool
    unsafe { g.call_by_hash(NATIVE_IS_VEHICLE_DOOR_DAMAGED, &a, 1) }.is_some_and(|r| r.bool())
}

pub fn is_door_damaged(g: &Game<'_>, h: ScriptHandle, slot: DoorSlot) -> bool {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index());
    // SAFETY: VEHICLE::IS_VEHICLE_DOOR_DAMAGED(Handle, i32) -> bool
    unsafe { g.call_by_hash(NATIVE_IS_VEHICLE_DOOR_DAMAGED, &a, 1) }.is_some_and(|r| r.bool())
}

pub fn set_door_open(g: &Game<'_>, h: ScriptHandle, slot: DoorSlot, loose: bool, instant: bool) {
    let mut a = Args::new();
    a.handle(h)
        .i32(slot.script_index())
        .bool(loose)
        .bool(instant);
    // SAFETY: VEHICLE::SET_VEHICLE_DOOR_OPEN(Handle, i32, bool, bool) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_DOOR_OPEN, &a, 0) };
}

pub fn set_door_shut(g: &Game<'_>, h: ScriptHandle, slot: DoorSlot, instant: bool) {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index()).bool(instant);
    // SAFETY: VEHICLE::SET_VEHICLE_DOOR_SHUT(Handle, i32, bool) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_DOOR_SHUT, &a, 0) };
}

pub fn set_all_doors_shut(g: &Game<'_>, h: ScriptHandle, instant: bool) {
    let mut a = Args::new();
    a.handle(h).bool(instant);
    // SAFETY: VEHICLE::SET_VEHICLE_DOORS_SHUT(Handle, bool) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_DOORS_SHUT, &a, 0) };
}

pub fn set_door_broken(g: &Game<'_>, h: ScriptHandle, slot: DoorSlot, delete_door: bool) {
    let mut allow = Args::new();
    allow.handle(h).i32(slot.script_index()).bool(true);
    // SAFETY: VEHICLE::SET_DOOR_ALLOWED_TO_BE_BROKEN_OFF(Handle, i32, bool) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_DOOR_ALLOWED_TO_BE_BROKEN_OFF, &allow, 0) };

    let mut a = Args::new();
    a.handle(h).i32(slot.script_index()).bool(delete_door);
    // SAFETY: VEHICLE::SET_VEHICLE_DOOR_BROKEN(Handle, i32, bool) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_DOOR_BROKEN, &a, 0) };
}

pub fn engine_health(g: &Game<'_>, h: ScriptHandle) -> f32 {
    let mut a = Args::new();
    a.handle(h);
    // SAFETY: VEHICLE::GET_VEHICLE_ENGINE_HEALTH(Handle) -> f32
    unsafe { g.call_by_hash(NATIVE_GET_VEHICLE_ENGINE_HEALTH, &a, 1) }
        .map_or(1000.0, |r| r.f32())
}

pub fn set_engine_health(g: &Game<'_>, h: ScriptHandle, hp: f32) {
    let mut a = Args::new();
    a.handle(h).f32(hp.clamp(-1000.0, 1000.0));
    // SAFETY: VEHICLE::SET_VEHICLE_ENGINE_HEALTH(Handle, f32) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_ENGINE_HEALTH, &a, 0) };
}

pub fn body_health(g: &Game<'_>, h: ScriptHandle) -> f32 {
    let mut a = Args::new();
    a.handle(h);
    // SAFETY: VEHICLE::GET_VEHICLE_BODY_HEALTH(Handle) -> f32
    unsafe { g.call_by_hash(NATIVE_GET_VEHICLE_BODY_HEALTH, &a, 1) }
        .map_or(1000.0, |r| r.f32())
}

pub fn set_body_health(g: &Game<'_>, h: ScriptHandle, hp: f32) {
    let mut a = Args::new();
    a.handle(h).f32(hp.clamp(0.0, 1000.0));
    // SAFETY: VEHICLE::SET_VEHICLE_BODY_HEALTH(Handle, f32) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_BODY_HEALTH, &a, 0) };
}

pub fn petrol_tank_health(g: &Game<'_>, h: ScriptHandle) -> f32 {
    let mut a = Args::new();
    a.handle(h);
    // SAFETY: VEHICLE::GET_VEHICLE_PETROL_TANK_HEALTH(Handle) -> f32
    unsafe { g.call_by_hash(NATIVE_GET_VEHICLE_PETROL_TANK_HEALTH, &a, 1) }
        .map_or(1000.0, |r| r.f32())
}

pub fn set_petrol_tank_health(g: &Game<'_>, h: ScriptHandle, hp: f32) {
    let mut a = Args::new();
    a.handle(h).f32(hp.clamp(0.0, 1000.0));
    // SAFETY: VEHICLE::SET_VEHICLE_PETROL_TANK_HEALTH(Handle, f32) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_PETROL_TANK_HEALTH, &a, 0) };
}

pub fn is_driveable(g: &Game<'_>, h: ScriptHandle) -> bool {
    let mut a = Args::new();
    a.handle(h).bool(false).bool(false);
    // SAFETY: VEHICLE::IS_VEHICLE_DRIVEABLE(Handle, bool, bool) -> bool
    unsafe { g.call_by_hash(NATIVE_IS_VEHICLE_DRIVEABLE, &a, 1) }.map_or(true, |r| r.bool())
}

pub fn set_vehicle_fixed(g: &Game<'_>, veh: &Vehicle<'_>) {
    let _ = veh.repair();
    if let Ok(h) = veh.handle() {
        let mut a = Args::new();
        a.handle(h);
        // SAFETY: VEHICLE::SET_VEHICLE_FIXED(Handle) -> void
        let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_FIXED, &a, 0) };
    }
}

pub fn fix_all_tyres(veh: &Vehicle<'_>) {
    for w in Wheel::ALL {
        let _ = veh.fix_tyre(w);
    }
}

pub fn unlock_vehicle_no_key(g: &Game<'_>, h: ScriptHandle) {
    let mut a = Args::new();
    a.handle(h).i32(1);
    // SAFETY: VEHICLE::SET_VEHICLE_DOORS_LOCKED(Handle, i32) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_DOORS_LOCKED, &a, 0) };

    let mut b = Args::new();
    b.handle(h).bool(false);
    // SAFETY: verified immobiliser clear commands (Handle, bool) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_CLEAR_IMMOBILISER_A, &b, 0) };
    let _ = unsafe { g.call_by_hash(NATIVE_CLEAR_IMMOBILISER_B, &b, 0) };
}

pub fn is_window_intact(g: &Game<'_>, h: ScriptHandle, slot: WindowSlot) -> bool {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index());
    // SAFETY: VEHICLE::IS_VEHICLE_WINDOW_INTACT(Handle, i32) -> bool
    unsafe { g.call_by_hash(NATIVE_IS_VEHICLE_WINDOW_INTACT, &a, 1) }.map_or(true, |r| r.bool())
}

pub fn remove_window(g: &Game<'_>, h: ScriptHandle, slot: WindowSlot) {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index());
    // SAFETY: VEHICLE::REMOVE_VEHICLE_WINDOW(Handle, i32) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_REMOVE_VEHICLE_WINDOW, &a, 0) };
}

pub fn roll_down_window(g: &Game<'_>, h: ScriptHandle, slot: WindowSlot) {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index());
    // SAFETY: VEHICLE::ROLL_DOWN_WINDOW(Handle, i32) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_ROLL_DOWN_WINDOW, &a, 0) };
}

pub fn roll_up_window(g: &Game<'_>, h: ScriptHandle, slot: WindowSlot) {
    let mut a = Args::new();
    a.handle(h).i32(slot.script_index());
    // SAFETY: VEHICLE::ROLL_UP_WINDOW(Handle, i32) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_ROLL_UP_WINDOW, &a, 0) };
}

pub fn is_left_headlight_damaged(g: &Game<'_>, h: ScriptHandle) -> bool {
    let mut a = Args::new();
    a.handle(h);
    // SAFETY: VEHICLE::GET_IS_LEFT_VEHICLE_HEADLIGHT_DAMAGED(Handle) -> bool
    unsafe { g.call_by_hash(NATIVE_GET_IS_LEFT_HEADLIGHT_DAMAGED, &a, 1) }
        .is_some_and(|r| r.bool())
}

pub fn is_right_headlight_damaged(g: &Game<'_>, h: ScriptHandle) -> bool {
    let mut a = Args::new();
    a.handle(h);
    // SAFETY: VEHICLE::GET_IS_RIGHT_VEHICLE_HEADLIGHT_DAMAGED(Handle) -> bool
    unsafe { g.call_by_hash(NATIVE_GET_IS_RIGHT_HEADLIGHT_DAMAGED, &a, 1) }
        .is_some_and(|r| r.bool())
}

/// Captures a full live diagnostic snapshot of `veh`.
pub fn snapshot_vehicle(g: &Game<'_>, veh: &Vehicle<'_>) -> VehicleDiagnostics {
    let Ok(h) = veh.handle() else {
        return VehicleDiagnostics::default();
    };
    let mut d = VehicleDiagnostics {
        engine_hp: engine_health(g, h),
        body_hp: body_health(g, h),
        petrol_hp: petrol_tank_health(g, h),
        dirt: veh.dirt().unwrap_or(0.0).clamp(0.0, 1.0),
        engine_on: veh.is_engine_on().unwrap_or(false),
        driveable: is_driveable(g, h),
        power_pct: veh.power_percent().unwrap_or(0.0),
        bulletproof_tyres: !veh.tyres_can_burst().unwrap_or(true),
        door_count: veh.door_count().unwrap_or(0),
        wheel_count: veh.wheel_count().unwrap_or(4),
        left_headlight_damaged: is_left_headlight_damaged(g, h),
        right_headlight_damaged: is_right_headlight_damaged(g, h),
        ..Default::default()
    };

    for slot in DoorSlot::ALL {
        let i = slot.index();
        d.door_exists[i] = does_door_exist(g, h, slot);
        d.door_broken[i] = is_door_broken(g, h, slot);
        d.door_damaged[i] = is_door_damaged(g, h, slot);
        d.door_open[i] = veh.door_open_ratio(door_to_sdk(slot)).unwrap_or(0.0) > 0.15;
    }

    for slot in WheelSlot::ALL {
        let i = slot.index();
        let w = wheel_to_sdk(slot);
        d.tyre_burst[i] = veh.is_tyre_burst(w, false).unwrap_or(false);
        d.tyre_on_rim[i] = veh.is_tyre_burst(w, true).unwrap_or(false);
    }

    for slot in WindowSlot::ALL {
        d.window_intact[slot.index()] = is_window_intact(g, h, slot);
    }

    d
}

/// Re-applies every saved state in `plan` AFTER `SET_VEHICLE_FIXED` has finished reattaching the
/// single repaired panel or window (called on a short ~120 ms timer after `set_vehicle_fixed`).
pub fn apply_surgical_restore(g: &Game<'_>, veh: &Vehicle<'_>, plan: &SurgicalRestorePlan) {
    let Ok(h) = veh.handle() else {
        return;
    };
    for slot in DoorSlot::ALL {
        let i = slot.index();
        if plan.keep_doors_broken[i] {
            // `delete_door = true` avoids spawning duplicate doors on the ground during restore.
            set_door_broken(g, h, slot, true);
        } else if plan.keep_doors_open[i] {
            set_door_open(g, h, slot, false, true);
        }
    }
    for slot in WheelSlot::ALL {
        let i = slot.index();
        if plan.keep_tyres_burst[i] {
            let _ = veh.burst_tyre(wheel_to_sdk(slot), plan.keep_tyres_on_rim[i], 1000.0);
        }
    }
    for slot in WindowSlot::ALL {
        if plan.keep_windows_missing[slot.index()] {
            remove_window(g, h, slot);
        }
    }
    set_engine_health(g, h, plan.restore_engine_hp);
    set_body_health(g, h, plan.restore_body_hp);
    set_petrol_tank_health(g, h, plan.restore_petrol_hp);
    let _ = veh.set_dirt(plan.restore_dirt.clamp(0.0, 1.0));
}

// =================================================================================================
// Mechanic Animations & Audio Feedback
// =================================================================================================

pub fn start_mechanic_scenario(g: &Game<'_>, scenario_hash: u32) {
    let Ok(me) = g.player() else { return };
    let Ok(ped) = me.entity().handle() else { return };
    let hdg = me.heading().unwrap_or(0.0);
    unsafe {
        let mut clr = Args::new();
        clr.handle(ped).bool(false).bool(false);
        let _ = g.call_by_hash(NATIVE_CLEAR_PED_TASKS_IMMEDIATELY, &clr, 0);

        let mut a = Args::new();
        a.handle(ped)
            .u32(scenario_hash)
            .i32(-1)
            .bool(true)
            .u32(0)
            .f32(hdg)
            .bool(false);
        let _ = g.call_by_hash(NATIVE_TASK_START_SCENARIO_IN_PLACE_HASH, &a, 0);
    }
}

pub fn stop_mechanic_scenario(g: &Game<'_>) {
    let Ok(me) = g.player() else { return };
    if let Ok(ped) = me.entity().handle() {
        unsafe {
            let mut clr = Args::new();
            clr.handle(ped).bool(false).bool(false);
            let _ = g.call_by_hash(NATIVE_CLEAR_PED_TASKS_IMMEDIATELY, &clr, 0);
        }
    }
    let _ = me.clear_tasks();
}

/// Plays a subtle native HUD confirmation chime if available in this build (never errors).
pub fn play_complete_chime(g: &Game<'_>) {
    let _ = viper::audio::play_frontend(g, 0xC39B_8368u32, 0x2290_93E8u32);
}
