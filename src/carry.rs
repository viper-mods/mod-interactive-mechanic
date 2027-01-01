//! Non-blocking prop streaming, independent of the mechanic job and optional animation.
use crate::natives::Pin;
use crate::{core_logic::*, natives};
use viper::{Error, Game, Result, ScriptHandle, Vec3};
use viper_rt::engine::{self, Pool};
use viper_rt::layout::game::{archetype, model_request};

const RESIDENT_AFTER_MS: u64 = 350;
const STREAM_TIMEOUT_MS: u64 = 2500;

pub(super) struct Request(u16);

impl Drop for Request {
    fn drop(&mut self) {
        engine::release_model_request(self.0);
    }
}

pub(super) enum Visual {
    Waiting {
        since: u64,
        spec: CarryPropSpec,
        request: Option<Request>,
        checked_variant: bool,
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
    Checking {
        start: u64,
        sent: u64,
        index: usize,
        ticks: u8,
    },
    Attached,
    Follow {
        first_move: Option<bool>,
    },
}

impl Phase {
    // BodyProp lets each pin settle for two ticks and 120 ms. A long
    // scheduler gap must not trigger a burst of stale attempts.
    fn advance(&mut self, now: u64, confirmed: impl FnOnce(Pin) -> bool) -> Option<Pin> {
        let (start, index) = match self {
            Self::Created(start) if now > *start => (*start, 0),
            Self::Checking {
                start,
                sent,
                index,
                ticks,
            } => {
                *ticks = ticks.saturating_add(1);
                if now.saturating_sub(*start) < PIN_WINDOW_MS
                    && (*ticks < 2 || now.saturating_sub(*sent) < 120)
                {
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

fn follow_target(origin: Vec3, spine: Vec3, heading: f32, spec: CarryPropSpec) -> Option<Vec3> {
    if !origin.is_finite()
        || !spine.is_finite()
        || !heading.is_finite()
        || spine.distance(origin) > 2.0
        || spine == Vec3::ZERO
    {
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
    Store,
    Drawable,
    Pending,
    Timeout,
}

// Like VIper's spawn_object, accept a live drawable even when HAS_MODEL_LOADED
// is false. Also poll the actual request word, which Game::request_model hides.
fn readiness(word: bool, store: bool, drawable: impl FnOnce() -> bool, elapsed: u64) -> Readiness {
    if word {
        Readiness::Request
    } else if store {
        Readiness::Store
    } else if drawable() {
        Readiness::Drawable
    } else if elapsed >= STREAM_TIMEOUT_MS {
        Readiness::Timeout
    } else {
        Readiness::Pending
    }
}

fn probe_variant(ready: &Readiness, checked: bool, elapsed: u64) -> bool {
    *ready == Readiness::Timeout || (*ready == Readiness::Pending && !checked && elapsed >= RESIDENT_AFTER_MS)
}

// Alternate meshes from Trainer's 1.0.2.1 Vehicles & Parts catalog. Only use
// an already resident variant of the same part, never borrow a world object.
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

fn prop_id(hash: u64) -> Option<u32> {
    let info = engine::lookup_model(hash)?;
    (!matches!(info.kind, archetype::TYPE_PED | archetype::TYPE_VEHICLE)).then_some(info.id)
}

impl Visual {
    pub fn request(spec: CarryPropSpec, since: u64) -> Self {
        let hash = spec.model_hash;
        let Some(id) = prop_id(hash) else {
            viper::log!("carry: unknown or invalid prop {hash:#018x}");
            return Self::Unavailable;
        };
        let word = engine::request_model(id);
        let request = (word & model_request::INDEX_MASK != 0).then(|| Request(word));
        viper::log!(
            "carry: model requested {} {hash:#018x} id={id:#x} word={word:#x} accepted={}",
            spec.prop_name,
            request.is_some()
        );
        Self::Waiting {
            since,
            spec,
            request,
            checked_variant: false,
        }
    }

    // Called only on request and the slow heartbeat. Drawable checks scan the object pool.
    pub fn stream(&mut self, g: &Game<'_>, now: u64) {
        let Self::Waiting {
            since,
            spec,
            request,
            checked_variant,
        } = self
        else {
            return;
        };
        let mut spec = *spec;
        let hash = spec.model_hash;
        let elapsed = now.saturating_sub(*since);
        let ready = readiness(
            request
                .as_ref()
                .is_some_and(|r| engine::model_request_loaded(r.0)),
            prop_id(hash).is_some_and(engine::model_loaded),
            || engine::object_model_in_use(hash).is_some(),
            elapsed,
        );
        match ready {
            Readiness::Pending | Readiness::Timeout => {
                if !probe_variant(&ready, *checked_variant, elapsed) {
                    return;
                }
                *checked_variant = true;
                let Some(&alt) = variants(hash).iter().find(|&&h| {
                    prop_id(h).is_some_and(|id| {
                        engine::model_loaded(id) || engine::object_model_in_use(h).is_some()
                    })
                }) else {
                    if ready == Readiness::Timeout {
                        viper::log!("carry: streaming timed out {hash:#018x} after {elapsed} ms");
                        *self = Self::Unavailable;
                    }
                    return;
                };
                viper::log!("carry: original {hash:#018x} still pending after {elapsed} ms");
                // Release the original, never retain a request for the wrong mesh.
                *request = None;
                spec.model_hash = alt;
                viper::log!("carry: loaded resident variant {alt:#018x}");
            }
            _ => viper::log!("carry: loaded {hash:#018x} via {ready:?} after {elapsed} ms"),
        }
        let next = Self::spawn(g, spec, request.take()).unwrap_or_else(|e| {
            viper::log!("carry: spawn failed {e:?}, still fittable");
            Self::Unavailable
        });
        *self = next;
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
        // SDK wrapper would reject request-word-only readiness a second time.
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
            Self::Waiting { spec, .. } => viper::log!(
                "carry: cancelled pending {:#018x} reason={reason}",
                spec.model_hash
            ),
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
        assert_eq!(readiness(false, true, || panic!(), 0), Readiness::Store);
        assert_eq!(
            readiness(true, false, || panic!(), STREAM_TIMEOUT_MS),
            Readiness::Request
        );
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
        assert_eq!(
            readiness(false, false, || false, STREAM_TIMEOUT_MS - 1),
            Readiness::Pending
        );
        assert_eq!(
            readiness(false, false, || false, STREAM_TIMEOUT_MS),
            Readiness::Timeout
        );
        assert_eq!(
            readiness(false, false, || true, STREAM_TIMEOUT_MS),
            Readiness::Drawable
        );
    }

    #[test]
    fn early_resident_probe_runs_once_and_rechecks_at_timeout() {
        assert!(!probe_variant(&Readiness::Pending, false, 349));
        assert!(probe_variant(&Readiness::Pending, false, 350));
        assert!(!probe_variant(&Readiness::Pending, true, 700));
        assert!(probe_variant(&Readiness::Timeout, true, STREAM_TIMEOUT_MS));
        assert!(!probe_variant(&Readiness::Drawable, false, 350));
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
