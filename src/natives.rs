//! 100% disassembly-verified GTA VI `1.0.2.1` (`game_scarlett_master.exe`) native bridge for
//! Interactive Mechanic.
//!
//! Every hash and argument layout below was verified directly against `profiles/natives.1.0.2.1.json`
//! and `game_scarlett_master.exe` native handler disassembly + VIper SDK (`crates/viper`).

use viper::commands::Args;
use viper::{Door, Game, ScriptHandle, Vec3, Vehicle, Wheel};
use viper_rt::hash::joaat;

use crate::core_logic::{
    DetachedParts, DoorSlot, Pt3, SurgicalRestorePlan, VehicleBonePositions, VehicleDiagnostics,
    WheelSlot, WindowSlot, WorkAnimKind,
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

/// `(Handle veh, i32 modKit) -> void` (`VEHICLE::SET_VEHICLE_MOD_KIT`, RVA `0x04A93DF0`).
const NATIVE_SET_VEHICLE_MOD_KIT: u64 = 0x3A33_F4F9_46FA_55EE;
/// `(Handle veh, u32 itemHash, bool) -> void` (`VEHICLE::_ADD_MOD_ITEM_TO_VEHICLE`, RVA `0x04A7E390`).
/// Verified in `profiles/natives.1.0.2.1.json`, `vicehook_bridge.rs`, and `trainer/veh_extras.rs`.
const NATIVE_ADD_MOD_ITEM_TO_VEHICLE: u64 = 0xF8D9_720A_B963_3C40;
/// `(Handle veh, u32 itemHash) -> void` (`VEHICLE::_REMOVE_MOD_ITEM_FROM_VEHICLE`, RVA `0x04A8CF40`).
const NATIVE_REMOVE_MOD_ITEM_FROM_VEHICLE: u64 = 0xBAF4_5734_DD93_7C4E;
/// `(Handle veh, u32 itemHash) -> bool` (`VEHICLE::_IS_MOD_INSTALLED_ON_VEHICLE`, RVA `0x04A89070`).
const NATIVE_IS_MOD_INSTALLED_ON_VEHICLE: u64 = 0x2A3E_F9B7_C56C_783A;

/// Verified GTA VI `1.0.2.1` mechanical & performance upgrade natives (`profiles/natives.1.0.2.1.json` & `trainer/veh_extras.rs`).
const NATIVE_OVERRIDE_NITROUS_CAPACITY: u64 = 0x2004_0CD6_E831_8D64; // (Handle, f32) RVA 0x04A8C300
const NATIVE_SET_NITROUS_LEVEL: u64 = 0xF860_8BD9_6BB7_A1E7; // (Handle, f32) RVA 0x04A907B0
const NATIVE_SET_VEHICLE_REDUCE_GRIP: u64 = 0x1196_3553_6CC8_6D8E; // (Handle, bool) RVA 0x04A94350
const NATIVE_SET_VEHICLE_CAN_DEFORM_WHEELS: u64 = 0x62DC_6767_1EB5_7C32; // (Handle, bool) RVA 0x04A92330
const NATIVE_SET_VEHICLE_WHEELS_CAN_BREAK: u64 = 0xFD8A_0488_7C6E_C83B; // (Handle, bool) RVA 0x04A94F50
const NATIVE_SET_VEHICLE_ENGINE_CAN_DEGRADE: u64 = 0x58E3_D977_B71B_3EC8; // (Handle, bool) RVA 0x04A930A0
const NATIVE_SET_DISABLE_VEHICLE_ENGINE_FIRES: u64 = 0xD4F9_46A1_2EB9_11A0; // (Handle, bool) RVA 0x04A80870
const NATIVE_MODIFY_VEHICLE_TOP_SPEED: u64 = 0x8B35_3295_CA52_6C73; // (Handle, f32) RVA 0x04A8BE20

/// `(Handle ped, i32 ms)` — Verified GTA VI `TASK_CROUCH` (`CTaskCrouch`, posture mode 1 -> 0).
const NATIVE_TASK_CROUCH: u64 = 0x6794_53DC_5EB4_A040;
/// `(Handle ped, bool)` — Verified GTA VI `TASK::CLEAR_PED_TASKS` (clears primary + secondary tasks).
const NATIVE_CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
/// `(Handle ped)` — Verified GTA VI `TASK::CLEAR_PED_SECONDARY_TASK` (RVA `0x044BD4D0`, safe even near/in vehicles).
const NATIVE_CLEAR_PED_SECONDARY_TASK: u64 = 0x06DF_28F8_E893_1309;

/// Verified GTA VI `1.0.2.1` prop attach/detach/delete/collision & ped bone natives.
const NATIVE_IS_ENTITY_ATTACHED_TO_ENTITY: u64 = 0x6B68_FAC1_EAB5_C3AD;
const NATIVE_IS_ENTITY_VISIBLE: u64 = 0x805B_FB35_0036_9134;
const NATIVE_ATTACH_ENTITY_TO_ENTITY: u64 = 0x54F8_6920_9464_42C7; // RVA 0x03C05B90 (14-slot verified layout)
const NATIVE_DETACH_ENTITY: u64 = 0x4071_352C_9B32_1629; // RVA 0x03C071E0
const NATIVE_SET_ENTITY_COLLISION: u64 = 0xF6BA_C473_0990_7DF6; // RVA 0x03C134D0
const NATIVE_GET_ENTITY_ATTACHED_TO: u64 = 0x75A9_9B7E_A928_EC77;
const NATIVE_SET_ENTITY_NO_COLLISION_ENTITY: u64 = 0x7DDC_3C72_1FC8_40F9; // RVA 0x03C14850
const NATIVE_FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485; // RVA 0x03C08A00

/// Verified GTA VI `1.0.2.1` scripted upper-body animation natives (`trainer/char_extras.rs`).
const NATIVE_DOES_ANIM_DICT_EXIST: u64 = 0xF280_EAF2_AC80_BB34;
const NATIVE_REQUEST_ANIM_DICT: u64 = 0xCDE0_6B4B_579D_5D52;
const NATIVE_HAS_ANIM_DICT_LOADED: u64 = 0xFF64_BF35_D800_9017;
const NATIVE_PLAY_ENTITY_SCRIPTED_ANIM: u64 = 0xB818_030E_885E_113A;
const NATIVE_STOP_ANIM_TASK: u64 = 0x2BF1_5FF5_6800_C95E;

/// Candidate GTA VI two-handed carry animations (probed via `DOES_ANIM_DICT_EXIST` before ever requesting).
pub const CARRY_ANIM_CANDIDATES: [(&str, &str); 3] = [
    ("anim@heists@box_carry@", "idle"),
    ("anim@mp_carrying", "idle"),
    ("amb@world_human_janitor@male@idle_a", "idle_a"),
];

/// Binary-verified 0x90-byte 16-byte-aligned `ScriptedAnimParams` for `PLAY_ENTITY_SCRIPTED_ANIM`.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct ScriptedAnimParams {
    header: u64,
    anim_dict_hash: u32,
    anim_clip_hash: u32,
    start_phase: f32,
    playback_rate: f32,
    weight: f32,
    filter_hash: u32,
    blend_in_duration: f32,
    blend_out_duration: f32,
    duration_ms: i32,
    pad_2c: [u8; 12],
    anim_flags: u64,
    secondary_flags: u64,
    ik_control_flags: u64,
    blend_in_override: f32,
    pad_54: u32,
    initial_pos: [f32; 3],
    pad_64: u32,
    initial_rot: [f32; 3],
    pad_74: u32,
    facial_clip_hash: u32,
    pad_7c: [u32; 3],
    b_flag: u8,
    pad_89: [u8; 7],
}

const _: () = assert!(core::mem::size_of::<ScriptedAnimParams>() == 0x90);

impl ScriptedAnimParams {
    fn upper_body_loop(dict: u32, clip: u32) -> Self {
        // AF_LOOPING (1) | AF_UPPERBODY (16) | AF_SECONDARY (32) = 49:
        // Strictly upper-body movable animation — NEVER locks walking or camera controls!
        Self {
            header: 0,
            anim_dict_hash: dict,
            anim_clip_hash: clip,
            start_phase: 0.0,
            playback_rate: 1.0,
            weight: 1.0,
            filter_hash: 0,
            blend_in_duration: 0.25,
            blend_out_duration: 0.25,
            duration_ms: -1,
            pad_2c: [0; 12],
            anim_flags: (1 << 0) | (1 << 4) | (1 << 5),
            secondary_flags: 1,
            ik_control_flags: 0,
            blend_in_override: -1.0,
            pad_54: 0,
            initial_pos: [0.0; 3],
            pad_64: 0,
            initial_rot: [0.0; 3],
            pad_74: 0,
            facial_clip_hash: 0,
            pad_7c: [0; 3],
            b_flag: 0,
            pad_89: [0; 7],
        }
    }
}

pub fn should_crouch_for(kind: WorkAnimKind) -> bool {
    matches!(kind, WorkAnimKind::TireWork)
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
    let idx = bone_index(g, h, bone_name)?;
    let v = bone_position(g, h, idx)?;
    let pt = Pt3::new(v.x, v.y, v.z);
    pt.is_nonzero().then_some(pt)
}

fn bone_index(g: &Game<'_>, h: ScriptHandle, bone_name: &str) -> Option<i32> {
    let mut a = Args::new();
    a.handle(h).u32(joaat(bone_name));
    // SAFETY: ENTITY::GET_ENTITY_BONE_INDEX_BY_NAME(Handle, u32) -> i32.
    let idx = unsafe { g.call_by_hash(NATIVE_GET_ENTITY_BONE_INDEX_BY_NAME, &a, 1) }?.i32();
    (idx >= 0).then_some(idx)
}

pub fn prop_loaded(g: &Game<'_>, hash: u64) -> bool {
    let mut args = Args::new();
    args.u64(hash);
    // SAFETY: STREAMING::HAS_MODEL_LOADED(u64) -> bool, RVA 0x44695E0.
    unsafe { g.call_by_hash(0x622A_2E49_ED7C_4747, &args, 1) }.is_some_and(|r| r.bool())
}

pub fn wheel_broken(g: &Game<'_>, h: ScriptHandle, bone: i32) -> Option<bool> {
    if bone <= 0 {
        return None;
    }
    let mut args = Args::new();
    args.handle(h).i32(bone);
    // SAFETY: ENTITY::_IS_FRAGMENT_BONE_BROKEN(Handle, i32), RVA 0x3C0EBB0.
    Some(unsafe { g.call_by_hash(0xD336_C479_8690_C1D2, &args, 1) }?.bool())
}

fn removable_bone(index: Option<i32>) -> Option<i32> {
    index.filter(|&i| i > 0)
}

#[test]
fn never_break_a_missing_or_root_fragment() {
    for invalid in [None, Some(-1), Some(0)] {
        assert_eq!(removable_bone(invalid), None);
    }
    assert_eq!(removable_bone(Some(37)), Some(37));
}

pub fn wheel_fragment(g: &Game<'_>, h: ScriptHandle, slot: WheelSlot) -> Option<bool> {
    wheel_broken(g, h, bone_index(g, h, slot.bone_name())?)
}

pub fn detach_wheel(g: &Game<'_>, h: ScriptHandle, slot: WheelSlot) -> Option<i32> {
    // 0 selects the entire fragment in the native. Never pass the root,
    // a wheel ordinal, a script tyre index or an estimated location.
    let bone = removable_bone(bone_index(g, h, slot.bone_name()))?;
    if !wheel_broken(g, h, bone)? {
        let mut args = Args::new();
        args.handle(h).i32(bone).bool(true);
        // SAFETY: ENTITY::_BREAK_ENTITY_FRAGMENT_AT_BONE(Handle, i32, bool),
        // RVA 0x3C05E80. The game validates the bone's fragment group.
        unsafe { g.call_by_hash(0x6794_003C_E830_F2E7, &args, 0) }?;
    }
    Some(bone)
}

pub fn bone_position(g: &Game<'_>, h: ScriptHandle, idx: i32) -> Option<Vec3> {
    let mut b = Args::new();
    b.handle(h).i32(idx);
    // SAFETY: ENTITY::GET_WORLD_POSITION_OF_ENTITY_BONE(Handle, i32) -> Vec3 (2 slots)
    let v = unsafe { g.call_by_hash(NATIVE_GET_WORLD_POSITION_OF_ENTITY_BONE, &b, 2) }?.vec3();
    v.is_finite().then_some(v)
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

/// Calls `VEHICLE::SET_VEHICLE_MOD_KIT(veh, 0)` so native vehicle customisation items apply cleanly.
pub fn ensure_mod_kit(g: &Game<'_>, h: ScriptHandle) {
    let mut a = Args::new();
    a.handle(h).i32(0);
    // SAFETY: VEHICLE::SET_VEHICLE_MOD_KIT(Handle, i32) -> void (RVA 0x04A93DF0)
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_MOD_KIT, &a, 0) };
}

/// Installs a verified GTA VI `1.0.2.1` vehicle customisation item using `_ADD_MOD_ITEM_TO_VEHICLE`
/// (`0xF8D9720AB9633C40`, `(Handle, u32 hash, bool false)`), avoiding the inverted hash in pinned SDK.
pub fn add_mod_item(g: &Game<'_>, h: ScriptHandle, item_hash: u32) -> bool {
    ensure_mod_kit(g, h);
    let mut a = Args::new();
    a.handle(h).u32(item_hash).bool(false);
    // SAFETY: VEHICLE::_ADD_MOD_ITEM_TO_VEHICLE(Handle, u32, bool) -> void (RVA 0x04A7E390)
    unsafe { g.call_by_hash(NATIVE_ADD_MOD_ITEM_TO_VEHICLE, &a, 0) }.is_some()
}

/// Removes a verified GTA VI `1.0.2.1` vehicle customisation item using `_REMOVE_MOD_ITEM_FROM_VEHICLE`
/// (`0xBAF45734DD937C4E`, `(Handle, u32 hash)`).
pub fn remove_mod_item(g: &Game<'_>, h: ScriptHandle, item_hash: u32) -> bool {
    ensure_mod_kit(g, h);
    let mut a = Args::new();
    a.handle(h).u32(item_hash);
    // SAFETY: VEHICLE::_REMOVE_MOD_ITEM_FROM_VEHICLE(Handle, u32) -> void (RVA 0x04A8CF40)
    unsafe { g.call_by_hash(NATIVE_REMOVE_MOD_ITEM_FROM_VEHICLE, &a, 0) }.is_some()
}

/// Queries `VEHICLE::_IS_MOD_INSTALLED_ON_VEHICLE(Handle, u32) -> bool`.
pub fn is_mod_installed(g: &Game<'_>, h: ScriptHandle, item_hash: u32) -> bool {
    let mut a = Args::new();
    a.handle(h).u32(item_hash);
    // SAFETY: VEHICLE::_IS_MOD_INSTALLED_ON_VEHICLE(Handle, u32) -> bool (RVA 0x04A89070)
    unsafe { g.call_by_hash(NATIVE_IS_MOD_INSTALLED_ON_VEHICLE, &a, 1) }.is_some_and(|r| r.bool())
}

/// Installs & fills a full Nitrous Oxide (N2O) bottle kit on the vehicle.
pub fn install_nitrous_kit(g: &Game<'_>, h: ScriptHandle) {
    let mut cap = Args::new();
    cap.handle(h).f32(100.0);
    // SAFETY: VEHICLE::_OVERRIDE_NITROUS_CAPACITY(Handle, f32) -> void (RVA 0x04A8C300)
    let _ = unsafe { g.call_by_hash(NATIVE_OVERRIDE_NITROUS_CAPACITY, &cap, 0) };

    let mut lvl = Args::new();
    lvl.handle(h).f32(1.0);
    // SAFETY: VEHICLE::_SET_NITROUS_LEVEL(Handle, f32) -> void (RVA 0x04A907B0)
    let _ = unsafe { g.call_by_hash(NATIVE_SET_NITROUS_LEVEL, &lvl, 0) };
}

/// Swaps between Drift Slicks (`reduce_grip = true`) and Street Performance Grip (`false`).
pub fn set_drift_tyres(g: &Game<'_>, h: ScriptHandle, drift: bool) {
    let mut a = Args::new();
    a.handle(h).bool(drift);
    // SAFETY: VEHICLE::SET_VEHICLE_REDUCE_GRIP(Handle, bool) -> void (RVA 0x04A94350)
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_REDUCE_GRIP, &a, 0) };
}

/// Installs reinforced forged wheel hubs & suspension (wheels cannot deform or snap off).
pub fn install_reinforced_suspension(g: &Game<'_>, h: ScriptHandle) {
    let mut a = Args::new();
    a.handle(h).bool(false);
    // SAFETY: VEHICLE::SET_VEHICLE_CAN_DEFORM_WHEELS(Handle, bool) -> void (RVA 0x04A92330)
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_CAN_DEFORM_WHEELS, &a, 0) };
    // SAFETY: VEHICLE::SET_VEHICLE_WHEELS_CAN_BREAK(Handle, bool) -> void (RVA 0x04A94F50)
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_WHEELS_CAN_BREAK, &a, 0) };
    set_body_health(g, h, 1000.0);
}

/// Installs a Forged Engine Block: 100% engine/fuel health, fireproof, and zero engine degradation.
pub fn install_forged_engine_block(g: &Game<'_>, h: ScriptHandle) {
    set_engine_health(g, h, 1000.0);
    set_petrol_tank_health(g, h, 1000.0);
    let mut no_deg = Args::new();
    no_deg.handle(h).bool(false);
    // SAFETY: VEHICLE::SET_VEHICLE_ENGINE_CAN_DEGRADE(Handle, bool) -> void (RVA 0x04A930A0)
    let _ = unsafe { g.call_by_hash(NATIVE_SET_VEHICLE_ENGINE_CAN_DEGRADE, &no_deg, 0) };

    let mut no_fire = Args::new();
    no_fire.handle(h).bool(true);
    // SAFETY: VEHICLE::SET_DISABLE_VEHICLE_ENGINE_FIRES(Handle, bool) -> void (RVA 0x04A80870)
    let _ = unsafe { g.call_by_hash(NATIVE_SET_DISABLE_VEHICLE_ENGINE_FIRES, &no_fire, 0) };
    unlock_vehicle_no_key(g, h);
}

/// Installs a Performance Exhaust & Top-Speed tune (`+25%` top speed modifier).
pub fn install_performance_exhaust(g: &Game<'_>, h: ScriptHandle, veh: &Vehicle<'_>) {
    let mut a = Args::new();
    a.handle(h).f32(25.0);
    // SAFETY: VEHICLE::MODIFY_VEHICLE_TOP_SPEED(Handle, f32) -> void (RVA 0x04A8BE20)
    let _ = unsafe { g.call_by_hash(NATIVE_MODIFY_VEHICLE_TOP_SPEED, &a, 0) };
    let cur = veh.power_percent().unwrap_or(0.0);
    if cur < 25.0 {
        let _ = veh.set_power_percent(25.0);
    }
}

/// Captures a full live diagnostic snapshot of `veh`, merging persistent per-vehicle `tracked`
/// detached parts so closing & reopening the hood NEVER loses a detached panel/tire/window.
pub fn snapshot_vehicle_with_tracked(
    g: &Game<'_>,
    veh: &Vehicle<'_>,
    tracked: Option<&DetachedParts>,
) -> VehicleDiagnostics {
    let mut d = snapshot_vehicle(g, veh);
    if let Some(t) = tracked {
        d.merge_detached(t);
    }
    d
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
        if plan.keep_wheels_removed[i] {
            let bone = detach_wheel(g, h, slot);
            viper::log!("wheel: restore missing {slot:?} bone={bone:?}");
        } else if plan.keep_tyres_burst[i] {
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
// Non-Locking Crouch Posture & Audio Feedback
// =================================================================================================

/// Gently crouches the player ped for a strictly bounded duration (`500..=3500 ms`).
/// Never uses infinite (`-1`) or vehicle-attached scenarios that lock PC/gamepad controls.
pub fn start_bounded_crouch(g: &Game<'_>, duration_ms: i32) {
    let Ok(me) = g.player() else { return };
    let Ok(ped) = me.entity().handle() else { return };
    let clamped = duration_ms.clamp(500, 3_500);
    let mut a = Args::new();
    a.handle(ped).i32(clamped);
    // SAFETY: TASK::TASK_CROUCH(Handle ped, i32 ms) -> void
    let _ = unsafe { g.call_by_hash(NATIVE_TASK_CROUCH, &a, 0) };
}

/// Releases any active mechanic task & guarantees the player ped is NEVER frozen in place.
pub fn clear_mechanic_tasks(g: &Game<'_>) {
    let Ok(me) = g.player() else { return };
    if let Ok(ped) = me.entity().handle() {
        let mut unfreeze = Args::new();
        unfreeze.handle(ped).bool(false);
        // SAFETY: ENTITY::FREEZE_ENTITY_POSITION(Handle, bool) -> void (RVA 0x03C08A00)
        let _ = unsafe { g.call_by_hash(NATIVE_FREEZE_ENTITY_POSITION, &unfreeze, 0) };

        let mut a = Args::new();
        a.handle(ped).bool(true);
        // SAFETY: TASK::CLEAR_PED_TASKS(Handle ped, bool) -> void
        let _ = unsafe { g.call_by_hash(NATIVE_CLEAR_PED_TASKS, &a, 0) };
    }
    let _ = me.clear_tasks();
}

/// Plays a subtle native HUD confirmation chime if available in this build (never errors).
pub fn play_complete_chime(g: &Game<'_>) {
    let _ = viper::audio::play_frontend(g, 0xC39B_8368u32, 0x2290_93E8u32);
}

// =================================================================================================
// Verified GTA VI 1.0.2.1 Prop Carry Attachment & Upper-Body Carry Animation Helpers
// =================================================================================================

/// Convert the RAGE9 skeleton hash to a live index, as in VIper Dual Wield.
/// GTA V's 16-bit tag 0x60F2 is not a VI skeleton hash.
pub fn carry_bone(me: &viper::Ped<'_>) -> Option<i32> {
    use viper::native_mesh::{ped_skeleton, skeleton_bone_index};
    use viper_rt::layout::game::native_mesh::BONE_SPINE3;
    skeleton_bone_index(ped_skeleton(me), BONE_SPINE3)
}

pub fn carry_attached(g: &Game<'_>, prop: ScriptHandle, ped: ScriptHandle) -> Option<bool> {
    let mut a = Args::new();
    a.handle(prop).handle(ped);
    // SAFETY: ENTITY::IS_ENTITY_ATTACHED_TO_ENTITY(Handle, Handle) -> bool
    Some(unsafe { g.call_by_hash(NATIVE_IS_ENTITY_ATTACHED_TO_ENTITY, &a, 1) }?.bool())
}

pub fn carry_visible(g: &Game<'_>, prop: ScriptHandle) -> Option<bool> {
    let mut a = Args::new();
    a.handle(prop);
    // SAFETY: ENTITY::IS_ENTITY_VISIBLE(Handle) -> bool
    Some(unsafe { g.call_by_hash(NATIVE_IS_ENTITY_VISIBLE, &a, 1) }?.bool())
}

// Some object classes override the virtual setter the typed SDK recognizes.
// Use the same game command and layout as VIper's vise_helpers in that case.
pub fn position_carry_prop(g: &Game<'_>, prop: ScriptHandle, at: Vec3) -> bool {
    let mut a = Args::new();
    a.handle(prop)
        .vec3(at)
        .bool(false)
        .bool(false)
        .bool(false)
        .f32(0.0);
    // SAFETY: ENTITY::SET_ENTITY_COORDS_NO_OFFSET(handle, vec3, bool, bool, bool, float).
    unsafe { g.call_by_hash(0x53E2_5C7A_DC65_CCAE, &a, 0) }.is_some()
}

pub fn carry_parent(g: &Game<'_>, prop: ScriptHandle) -> Option<ScriptHandle> {
    let mut a = Args::new();
    a.handle(prop);
    // SAFETY: ENTITY::GET_ENTITY_ATTACHED_TO(handle) returns a two-slot handle.
    Some(unsafe { g.call_by_hash(NATIVE_GET_ENTITY_ATTACHED_TO, &a, 2) }?.handle())
}

// Dual Wield and BodyProp pass three flags. Leave physics alone after pinning.
pub fn disable_carry_prop_collision(g: &Game<'_>, prop: ScriptHandle, ped: ScriptHandle) -> bool {
    let mut a = Args::new();
    a.handle(prop).bool(false).bool(false).bool(false);
    // SAFETY: ENTITY::SET_ENTITY_COLLISION(handle, bool, bool, bool).
    let disabled = unsafe { g.call_by_hash(NATIVE_SET_ENTITY_COLLISION, &a, 0) }.is_some();
    let mut pair = Args::new();
    pair.handle(prop).handle(ped).bool(false);
    // SAFETY: ENTITY::SET_ENTITY_NO_COLLISION_ENTITY(handle, handle, bool).
    let _ = unsafe { g.call_by_hash(NATIVE_SET_ENTITY_NO_COLLISION_ENTITY, &pair, 0) };
    disabled
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pin {
    Object,
    BodyProp,
    Ped,
}

fn pin_args(
    prop: ScriptHandle,
    ped: ScriptHandle,
    bone: i32,
    spec: crate::core_logic::CarryPropSpec,
    pin: Pin,
) -> Args {
    let (x, y, z) = spec.offset;
    let (pitch, roll, yaw) = spec.rot_deg;
    let mut a = Args::new();
    // 14 VI slots. Hostage Shield measured radians live. Keep both soft
    // pinning and collision off across the three observed flag combinations.
    a.handle(prop)
        .handle(ped)
        .i32(bone)
        .vec3(Vec3::new(x, y, z))
        .vec3(Vec3::new(pitch.to_radians(), roll.to_radians(), yaw.to_radians()))
        .bool(false)
        .bool(false)
        .bool(pin == Pin::Ped)
        .bool(pin != Pin::BodyProp)
        .i32(2);
    a
}

pub fn attach_carry_prop(
    g: &Game<'_>,
    prop: ScriptHandle,
    ped: ScriptHandle,
    bone: i32,
    spec: crate::core_logic::CarryPropSpec,
    pin: Pin,
) -> bool {
    let a = pin_args(prop, ped, bone, spec, pin);
    // SAFETY: ENTITY::ATTACH_ENTITY_TO_ENTITY, layout above. Dispatch only.
    unsafe { g.call_by_hash(NATIVE_ATTACH_ENTITY_TO_ENTITY, &a, 0) }.is_some()
}

#[cfg(test)]
#[test]
fn carry_command_packs_child_parent_index_radians_and_flags() {
    let child = ScriptHandle([11, 12]);
    let parent = ScriptHandle([21, 22]);
    for (pin, flags) in [
        (Pin::Object, [0, 0, 0, 1, 2]),
        (Pin::BodyProp, [0, 0, 0, 0, 2]),
        (Pin::Ped, [0, 0, 1, 1, 2]),
    ] {
        let a = pin_args(child, parent, 112, crate::core_logic::PROP_CAR_DOOR, pin);
        assert_eq!(&a.slots()[..5], &[11, 12, 21, 22, 112]);
        assert_eq!(a.slots()[8], core::f32::consts::FRAC_PI_2.to_bits() as u64);
        assert_eq!(&a.slots()[9..], &flags);
    }
}

pub fn detach_prop(g: &Game<'_>, prop: ScriptHandle) {
    let mut det = Args::new();
    det.handle(prop).bool(false).bool(false);
    // SAFETY: ENTITY::DETACH_ENTITY (0x4071_352C_9B32_1629)
    let _ = unsafe { g.call_by_hash(NATIVE_DETACH_ENTITY, &det, 0) };
}

/// Probes candidate carry anim dicts once via `DOES_ANIM_DICT_EXIST`; returns `(dict_hash, clip_hash)`
/// ONLY if a verified dictionary exists in this GTA VI build.
pub fn probe_carry_anim(g: &Game<'_>) -> Option<(u32, u32)> {
    for &(dict, clip) in &CARRY_ANIM_CANDIDATES {
        let dh = joaat(dict);
        let mut a = Args::new();
        a.u32(dh);
        // SAFETY: STREAMING::DOES_ANIM_DICT_EXIST(u32) -> bool
        let exists = unsafe { g.call_by_hash(NATIVE_DOES_ANIM_DICT_EXIST, &a, 1) }
            .is_some_and(|r| r.bool());
        if exists {
            let mut req = Args::new();
            req.u32(dh);
            // SAFETY: STREAMING::REQUEST_ANIM_DICT(u32) -> void
            let _ = unsafe { g.call_by_hash(NATIVE_REQUEST_ANIM_DICT, &req, 0) };
            return Some((dh, joaat(clip)));
        }
    }
    None
}

/// Plays a verified upper-body movable carry animation if its dict has finished streaming.
/// Never blocks walking, steering, or camera controls (`AF_LOOPING | AF_UPPERBODY | AF_SECONDARY`).
pub fn try_play_carry_anim(g: &Game<'_>, dict_hash: u32, clip_hash: u32) -> bool {
    let mut chk = Args::new();
    chk.u32(dict_hash);
    // SAFETY: STREAMING::HAS_ANIM_DICT_LOADED(u32) -> bool
    let loaded = unsafe { g.call_by_hash(NATIVE_HAS_ANIM_DICT_LOADED, &chk, 1) }
        .is_some_and(|r| r.bool());
    if !loaded {
        let mut req = Args::new();
        req.u32(dict_hash);
        let _ = unsafe { g.call_by_hash(NATIVE_REQUEST_ANIM_DICT, &req, 0) };
        return false;
    }
    let Ok(me) = g.player() else { return false };
    let Ok(ped) = me.entity().handle() else {
        return false;
    };
    let params = ScriptedAnimParams::upper_body_loop(dict_hash, clip_hash);
    let mut a = Args::new();
    a.handle(ped).ptr(&params as *const ScriptedAnimParams);
    // SAFETY: TASK::PLAY_ENTITY_SCRIPTED_ANIM (0xB818_030E_885E_113A) with binary-verified 0x90 struct
    unsafe { g.call_by_hash(NATIVE_PLAY_ENTITY_SCRIPTED_ANIM, &a, 0) }.is_some()
}

/// Stops ONLY the upper-body secondary carry animation (NEVER touches primary tasks or seated drivers!).
pub fn stop_carry_anim(g: &Game<'_>, dict_clip: Option<(u32, u32)>) {
    let Ok(me) = g.player() else { return };
    let Ok(ped) = me.entity().handle() else {
        return;
    };
    if let Some((dh, ch)) = dict_clip {
        let mut a = Args::new();
        a.handle(ped).u32(dh).u32(ch).f32(-4.0);
        // SAFETY: TASK::STOP_ANIM_TASK(Handle, u32, u32, f32) -> void
        let _ = unsafe { g.call_by_hash(NATIVE_STOP_ANIM_TASK, &a, 0) };
    }
    let mut sec = Args::new();
    sec.handle(ped);
    // SAFETY: TASK::CLEAR_PED_SECONDARY_TASK(Handle) -> void (safe even when seated!)
    let _ = unsafe { g.call_by_hash(NATIVE_CLEAR_PED_SECONDARY_TASK, &sec, 0) };
}
