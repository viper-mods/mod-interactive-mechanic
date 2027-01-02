//! Non-blocking prop streaming, independent of the mechanic job and optional animation.
use crate::natives::Pin;
use crate::{core_logic::*, natives};
use viper::{Error, Game, Result, ScriptHandle, Vec3};
use viper_rt::engine::{self, Pool};
use viper_rt::layout::game::archetype;
use viper_rt::link::{game_addr, game_timestamp};

const RESIDENT_AFTER_MS: u64 = 350;
const STREAM_TIMEOUT_MS: u64 = 2500;

// The non-ped, non-vehicle branch of HAS_MODEL_LOADED (1.0.2.1,
// 0x1B95EAD) converts the archetype's asset slot to a streaming object,
// then calls STREAMING_HAS_LOADED, *not* the ped/vehicle model store.
// Do not substitute the model id, or treat the packed slot as an object.
const INVALID_OBJECT: u32 = 0x0fff_ffff;
const TO_OBJECT: u32 = 0x04f4_3730;

fn prop_object(hash: u64) -> Option<u32> {
    if game_timestamp() != viper_rt::layout::game::TIMESTAMP {
        return None;
    }
    let arch = engine::archetype_ptr(hash);
    if !engine::plausible(arch) {
        return None;
    }
    // SAFETY: same live archetype lookup as the native, in this callback.
    // Verify the conversion routine before using its (u32, u32*) ABI.
    unsafe {
        let addr = game_addr(TO_OBJECT);
        if engine::rd::<[u8; 12]>(addr) != *b"\x89\xc8\xf7\xd0\xa9\xff\xff\x3f\x00\x74\x1c\x41"
            || engine::rd::<u64>(arch + archetype::MODEL_HASH) != hash
        {
            return None;
        }
        let slot = engine::rd::<u32>(arch + 0x5c);
        let mut object = INVALID_OBJECT;
        let convert: extern "C" fn(u32, *mut u32) = core::mem::transmute(addr);
        convert(slot, &mut object);
        (object < INVALID_OBJECT).then_some(object)
    }
}

struct Request(u32);

impl Drop for Request {
    fn drop(&mut self) {
        engine::release_streaming_object(self.0);
    }
}

pub(super) struct Visual {
    mesh: Mesh,
    preview: Option<crate::preview::Preview>,
    attempted: bool,
}

impl Visual {
    pub fn request(spec: CarryPropSpec, since: u64) -> Self {
        Self {
            mesh: Mesh::request(spec, since),
            preview: None,
            attempted: false,
        }
    }

    pub fn stream(&mut self, g: &Game<'_>, now: u64) {
        let Mesh::Waiting { spec, since, .. } = &self.mesh else { return };
        let (part, age) = (*spec, now.saturating_sub(*since));
        self.mesh.stream(g, now);
        if matches!(self.mesh, Mesh::Live { .. }) {
            self.clear_preview(g);
        } else if !self.attempted && (age >= RESIDENT_AFTER_MS || matches!(self.mesh, Mesh::Unavailable)) {
            self.attempted = true;
            self.preview = crate::preview::Preview::new(g, part);
            viper::log!("carry: preview requested={} after {age} ms", self.preview.is_some());
        }
    }

    pub fn frame(&mut self, g: &Game<'_>, ped: ScriptHandle, origin: Vec3, heading: f32) {
        if let Some(preview) = self.preview.as_mut() {
            preview.frame(g, ped, origin, heading);
        } else {
            self.mesh.frame(g, ped, origin, heading);
        }
    }

    fn clear_preview(&mut self, g: &Game<'_>) {
        if let Some(p) = self.preview.take() {
            p.clear(g);
        }
    }

    pub fn clear(&mut self, g: &Game<'_>, reason: &str) {
        self.clear_preview(g);
        self.mesh.clear(g, reason);
    }
}

enum Mesh {
    Waiting {
        since: u64,
        spec: CarryPropSpec,
        requests: [Option<Request>; 3],
        checked_variant: bool,
        failed: [bool; 3],
    },
    Live {
        handle: ScriptHandle,
        slot: u32,
        bone: i32,
        spec: CarryPropSpec,
        phase: Phase,
        // Keep any matching model request through the last frame of the carry.
        _request: Option<Request>,
    },
    Unavailable,
}

const PINS: [Pin; 3] = [Pin::Object, Pin::BodyProp, Pin::Ped];
const PIN_WINDOW_MS: u64 = 1500;

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum Phase {
    Created(u64),
    Checking { start: u64, sent: u64, index: usize, ticks: u8 },
    Attached,
    Follow { first_move: Option<bool> },
}

impl Phase {
    // BodyProp lets each pin settle for two ticks and 120 ms. A long
    // scheduler gap must not trigger a burst of stale attempts.
    fn advance(&mut self, now: u64, confirmed: impl FnOnce(Pin) -> bool) -> Option<Pin> {
        let (start, index) = match self {
            Self::Created(start) if now > *start => (*start, 0),
            Self::Checking { start, sent, index, ticks } => {
                *ticks = ticks.saturating_add(1);
                if now.saturating_sub(*start) < PIN_WINDOW_MS && (*ticks < 2 || now.saturating_sub(*sent) < 120) {
                    return None;
                }
                if confirmed(PINS[*index]) {
                    *self = Self::Attached;
                    return None;
                }
                (*start, *index + 1)
            }
            _ => return None,
        };
        if index == PINS.len() || now.saturating_sub(start) >= PIN_WINDOW_MS {
            *self = Self::Follow { first_move: None };
            return None;
        }
        *self = Self::Checking {
            start,
            sent: now,
            index,
            ticks: 0,
        };
        Some(PINS[index])
    }
}

pub(super) fn follow_target(origin: Vec3, spine: Vec3, heading: f32, spec: CarryPropSpec) -> Option<Vec3> {
    if !origin.is_finite() || !spine.is_finite() || !heading.is_finite() || spine.distance(origin) > 2.0 || spine == Vec3::ZERO {
        return None;
    }
    // Offsets are in the player's right/forward/up frame. Spine animation
    // supplies the origin without inheriting the skeleton's local axis twist.
    let [right, forward, up] = viper_rt::math::basis(heading);
    let (x, y, z) = spec.offset;
    Some(spine + right * x + forward * y + up * z)
}

#[derive(Debug, PartialEq)]
enum Readiness {
    Request,
    Native,
    Drawable,
    Pending,
    Timeout,
}

// Like VIper's spawn_object, accept a live drawable even when HAS_MODEL_LOADED
// is false. A live instance can already hold the drawable.
fn readiness(object: bool, native: bool, drawable: impl FnOnce() -> bool, elapsed: u64) -> Readiness {
    if object {
        Readiness::Request
    } else if native {
        Readiness::Native
    } else if drawable() {
        Readiness::Drawable
    } else if elapsed >= STREAM_TIMEOUT_MS {
        Readiness::Timeout
    } else {
        Readiness::Pending
    }
}

fn probe_variant(checked: bool, elapsed: u64) -> bool {
    elapsed >= STREAM_TIMEOUT_MS || (!checked && elapsed >= RESIDENT_AFTER_MS)
}

// Alternatives from Trainer’s Vehicles & Parts catalog. Never borrow a world object.
fn variants(hash: u64) -> &'static [u64] {
    if hash == PROP_CAR_BODY_PANEL.model_hash {
        &[0xF2EE_044D_848B_AB59] // Scrap Parts Carbodyparts 04A
    } else if hash == PROP_CAR_DOOR.model_hash {
        &[0x94F9_6629_7743_23ED] // Scrap Car Door 01B
    } else if hash == PROP_TYRE_NEW.model_hash {
        &[0xF94E_53A0_7A43_24C4, 0x39F2_E6D1_D831_F2AC] // Tyre New 01B/C
    } else {
        &[]
    }
}

fn candidates(hash: u64) -> impl Iterator<Item = u64> {
    core::iter::once(hash).chain(variants(hash).iter().copied()).take(3)
}

fn prop_id(hash: u64) -> Option<u32> {
    let info = engine::lookup_model(hash)?;
    (!matches!(info.kind, archetype::TYPE_PED | archetype::TYPE_VEHICLE)).then_some(info.id)
}

impl Mesh {
    pub fn request(spec: CarryPropSpec, since: u64) -> Self {
        let hash = spec.model_hash;
        let mut requests: [Option<Request>; 3] = [None, None, None];
        for (index, h) in candidates(hash).enumerate() {
            let id = prop_id(h);
            let object = id.and_then(|_| prop_object(h));
            // Streaming holds are flags, not per-mod counters. Never double-hold
            // shared objects or release an asset that was already resident.
            if let Some(o) = object {
                if !engine::streaming_object_loaded(o) && !requests.iter().flatten().any(|r| r.0 == o) {
                    engine::request_streaming_object(o);
                    requests[index] = Some(Request(o));
                }
            }
            viper::log!(
                "carry: {} candidate={index} hash={h:#018x} id={id:#x?} object={object:#x?} requested={}",
                spec.prop_name,
                requests[index].is_some()
            );
        }
        Self::Waiting {
            since,
            spec,
            requests,
            checked_variant: false,
            failed: [false; 3],
        }
    }

    // Only the slow heartbeat probes the object pool. Streaming checks are
    // constant-time and include the matching variants from the first tick.
    pub fn stream(&mut self, g: &Game<'_>, now: u64) {
        let Self::Waiting {
            since,
            spec,
            requests,
            checked_variant,
            failed,
        } = self
        else {
            return;
        };
        let elapsed = now.saturating_sub(*since);
        let hash = spec.model_hash;
        let probe = probe_variant(*checked_variant, elapsed);
        *checked_variant |= probe;
        for (index, h) in candidates(hash).enumerate() {
            if failed[index] || prop_id(h).is_none() {
                continue;
            }
            let object = prop_object(h);
            let ready = readiness(
                object.is_some_and(engine::streaming_object_loaded),
                natives::prop_loaded(g, h),
                || (index == 0 || probe) && engine::object_model_in_use(h).is_some(),
                elapsed,
            );
            if matches!(ready, Readiness::Pending | Readiness::Timeout) {
                continue;
            }
            viper::log!("carry: loaded {h:#018x} via {ready:?} after {elapsed} ms");
            let hold = requests
                .iter_mut()
                .find(|r| r.as_ref().is_some_and(|r| Some(r.0) == object))
                .and_then(Option::take);
            let chosen = CarryPropSpec { model_hash: h, ..*spec };
            match Self::spawn(g, chosen, hold) {
                Ok(live) => {
                    *self = live;
                    return;
                }
                Err(e) => {
                    viper::log!("carry: spawn failed {h:#018x} {e:?}");
                    // Try the next candidate on the next heartbeat. At most
                    // one factory call per heartbeat and one per mesh.
                    failed[index] = true;
                    break;
                }
            }
        }
        if elapsed >= STREAM_TIMEOUT_MS {
            viper::log!("carry: streaming timed out {hash:#018x} after {elapsed} ms");
            *self = Self::Unavailable;
        }
        if matches!(self, Self::Unavailable) {
            let _ = g.notify("Part model unavailable. You can still fit it.");
        }
    }

    fn spawn(g: &Game<'_>, spec: CarryPropSpec, request: Option<Request>) -> Result<Self> {
        let me = g.player()?;
        let ped = me.entity().handle()?;
        let bone = natives::carry_bone(&me).ok_or(Error::Refused("carry bone unavailable"))?;
        let heading = me.heading()?;
        let origin = me.position()?;
        let pos = natives::bone_position(g, ped, bone)
            .and_then(|spine| follow_target(origin, spine, heading, spec))
            .unwrap_or(me.ahead(1.0)?);
        if !pos.is_finite() || !heading.is_finite() {
            return Err(Error::InvalidArgument("carry transform"));
        }
        // Same engine factory and live-pool check as Game::spawn_object. The
        // SDK wrapper would recheck the ped/vehicle store for a prop.
        let ptr = engine::create_object(spec.model_hash, pos, heading);
        let slot = Pool::Objects
            .slot_of(ptr)
            .filter(|_| ptr != 0)
            .ok_or(Error::Refused("object creation"))?;
        // SAFETY: validated live object in this callback, owned by this carry.
        let handle = ScriptHandle(unsafe { engine::script_handle(ptr) });
        if handle.is_none() {
            // SAFETY: freshly created object with no script handle to retain.
            unsafe { engine::delete_object(ptr) };
            return Err(Error::Refused("created object deleted: no script handle"));
        }
        viper::log!("carry: object created {handle:?} slot={slot:#x} bone={bone}");
        if let Ok(entity) = g.entity_from_handle(handle) {
            let _ = entity.reset_alpha();
        }
        if !natives::disable_carry_prop_collision(g, handle, ped) {
            // SAFETY: never carry a solid object into the player's capsule.
            if Pool::Objects.slot_of(ptr) == Some(slot) {
                unsafe { engine::delete_object(ptr) };
            }
            return Err(Error::Refused("collision command unavailable"));
        }
        Ok(Self::Live {
            handle,
            slot,
            bone,
            spec,
            phase: Phase::Created(g.now_ms()),
            _request: request,
        })
    }

    pub fn frame(&mut self, g: &Game<'_>, ped: ScriptHandle, origin: Vec3, heading: f32) {
        let Self::Live {
            handle,
            slot,
            bone,
            spec,
            phase,
            ..
        } = self
        else {
            return;
        };
        let handle = *handle;
        let ptr = engine::entity_from_script_handle(handle.0);
        if ptr == 0 || Pool::Objects.slot_of(ptr) != Some(*slot) {
            viper::log!("carry: object {handle:?} gone externally");
            *self = Self::Unavailable;
            return;
        }
        let attempt = phase.advance(g.now_ms(), |pin| {
            let attached = natives::carry_attached(g, handle, ped);
            let parent = natives::carry_parent(g, handle);
            let held = attached == Some(true) || parent == Some(ped);
            let visible = natives::carry_visible(g, handle);
            let alpha = g.entity_from_handle(handle).and_then(|e| e.alpha());
            viper::log!("carry: {pin:?} held={held} attached={attached:?} parent={parent:?} visible={visible:?} alpha={alpha:?}");
            held
        });
        if let Some(pin) = attempt {
            let dispatched = natives::attach_carry_prop(g, handle, ped, *bone, *spec, pin);
            viper::log!("carry: attach {pin:?} bone={bone} dispatched={dispatched}");
        }
        if let Phase::Follow { first_move } = phase {
            if first_move.is_none() {
                // Don't compete with a delayed or unreported attachment.
                natives::detach_prop(g, handle);
                if Pool::Objects.slot_of(ptr) != Some(*slot) {
                    *self = Self::Unavailable;
                    return;
                }
                natives::disable_carry_prop_collision(g, handle, ped);
            }
            let moved = (|| {
                let spine = natives::bone_position(g, ped, *bone)?;
                let at = follow_target(origin, spine, heading, *spec)?;
                let obj = g.entity_from_handle(handle).ok()?.as_object()?;
                if obj.entity().slot() != *slot {
                    return None;
                }
                match obj.entity().set_position(at) {
                    Ok(()) => {}
                    Err(Error::Unsupported(_)) if natives::position_carry_prop(g, handle, at) => {}
                    Err(_) => return None,
                }
                let _ = obj.entity().set_heading(heading + spec.rot_deg.2.to_radians());
                // Confirm the first move by reading the transform, as dispatch
                // alone doesn't establish that the command worked.
                if *first_move != Some(true) {
                    let actual = obj.entity().position().ok()?;
                    if !actual.is_finite() || actual.distance(at) >= 0.1 {
                        return None;
                    }
                }
                Some(())
            })()
            .is_some();
            if first_move.is_none() || (moved && *first_move == Some(false)) {
                *first_move = Some(moved);
                viper::log!("carry: spine follow moved={moved}");
            }
        }
    }

    pub fn clear(&mut self, g: &Game<'_>, reason: &str) {
        match self {
            Self::Live { handle, slot, .. } => {
                let ptr = engine::entity_from_script_handle(handle.0);
                if ptr != 0 && Pool::Objects.slot_of(ptr) == Some(*slot) {
                    natives::detach_prop(g, *handle);
                    // SAFETY: only destroy our own object, checking generation again after detach.
                    if Pool::Objects.slot_of(ptr) == Some(*slot) {
                        unsafe { engine::delete_object(ptr) };
                    }
                    viper::log!("carry: delete requested {handle:?} reason={reason}");
                } else {
                    viper::log!("carry: {handle:?} already gone reason={reason}");
                }
            }
            Self::Waiting { spec, .. } => viper::log!("carry: cancelled pending {:#018x} reason={reason}", spec.model_hash),
            Self::Unavailable => viper::log!("carry: ended without object reason={reason}"),
        }
        *self = Self::Unavailable;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_prop_does_not_need_store_or_request() {
        assert_eq!(readiness(false, false, || true, 0), Readiness::Drawable);
        assert_eq!(readiness(false, true, || panic!(), 0), Readiness::Native);
        assert_eq!(readiness(true, false, || panic!(), STREAM_TIMEOUT_MS), Readiness::Request);
    }

    #[test]
    fn all_matching_candidates_fit_the_request_budget() {
        for spec in [PROP_CAR_DOOR, PROP_CAR_BODY_PANEL, PROP_TYRE_NEW, PROP_ENGINE_BLOCK] {
            let mut hashes = candidates(spec.model_hash);
            assert_eq!(hashes.next(), Some(spec.model_hash));
            assert!(hashes.eq(variants(spec.model_hash).iter().copied()));
        }
    }

    #[test]
    fn fallback_meshes_are_part_specific() {
        assert_eq!(variants(PROP_CAR_BODY_PANEL.model_hash), &[0xF2EE_044D_848B_AB59]);
        assert_eq!(variants(PROP_CAR_DOOR.model_hash), &[0x94F9_6629_7743_23ED]);
        assert_eq!(variants(PROP_TYRE_NEW.model_hash).len(), 2);
        assert!(variants(PROP_ENGINE_BLOCK.model_hash).is_empty());
    }

    #[test]
    fn streaming_wait_is_bounded_and_checks_drawable_at_deadline() {
        assert_eq!(readiness(false, false, || false, STREAM_TIMEOUT_MS - 1), Readiness::Pending);
        assert_eq!(readiness(false, false, || false, STREAM_TIMEOUT_MS), Readiness::Timeout);
        assert_eq!(readiness(false, false, || true, STREAM_TIMEOUT_MS), Readiness::Drawable);
    }

    #[test]
    fn early_resident_probe_runs_once_and_rechecks_at_timeout() {
        assert!(!probe_variant(false, 349));
        assert!(probe_variant(false, 350));
        assert!(!probe_variant(true, 700));
        assert!(probe_variant(true, STREAM_TIMEOUT_MS));
    }

    #[test]
    fn a_late_confirmation_stops_all_retries() {
        let mut p = Phase::Created(5);
        assert_eq!(p.advance(5, |_| panic!()), None);
        assert_eq!(p.advance(10, |_| panic!()), Some(Pin::Object));
        assert_eq!(p.advance(100, |_| panic!()), None);
        assert_eq!(p.advance(130, |_| false), Some(Pin::BodyProp));
        assert_eq!(p.advance(260, |_| panic!()), None);
        assert_eq!(p.advance(280, |pin| pin == Pin::BodyProp), None);
        assert_eq!(p, Phase::Attached);
        assert_eq!(p.advance(5000, |_| panic!()), None);
    }

    #[test]
    fn failed_pins_end_in_follow_without_restarting() {
        let mut p = Phase::Created(0);
        let mut sent = Vec::new();
        let mut checked = Vec::new();
        for now in (0..3000).step_by(16) {
            if let Some(pin) = p.advance(now, |pin| {
                checked.push(pin);
                false
            }) {
                sent.push(pin);
            }
        }
        assert_eq!(sent, PINS);
        assert_eq!(checked, PINS);
        assert_eq!(p, Phase::Follow { first_move: None });
    }

    #[test]
    fn stalled_hook_checks_last_pin_before_deadline_fallback() {
        let mut p = Phase::Created(0);
        p.advance(10, |_| panic!());
        let mut held = p;
        held.advance(PIN_WINDOW_MS, |_| true);
        assert_eq!(held, Phase::Attached);
        assert_eq!(p.advance(PIN_WINDOW_MS, |_| false), None);
        assert_eq!(p, Phase::Follow { first_move: None });
    }

    #[test]
    fn follow_rotates_with_player_and_rejects_bad_bones() {
        let origin = Vec3::new(10., 20., 30.);
        let spine = origin + Vec3::UP;
        let target = follow_target(origin, spine, core::f32::consts::FRAC_PI_2, PROP_CAR_DOOR).unwrap();
        assert!(target.distance(Vec3::new(9.54, 20.1, 30.92)) < 0.001);
        for bad in [Vec3::ZERO, origin + Vec3::UP * 4., Vec3::new(f32::NAN, 0., 0.)] {
            assert_eq!(follow_target(origin, bad, 0., PROP_CAR_DOOR), None);
        }
    }
}
