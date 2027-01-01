//! Non-blocking prop streaming, independent of the mechanic job and optional animation.
use crate::{core_logic::*, natives};
use viper::{Error, Game, Result, ScriptHandle};
use viper_rt::engine::{self, Pool};
use viper_rt::layout::game::{archetype, model_request};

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
    },
    Attached {
        handle: ScriptHandle,
        slot: u32,
        verified: bool,
        // Keep the asset pinned through the last frame of the carry.
        _request: Option<Request>,
    },
    Unavailable,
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
        Self::Waiting { since, spec, request }
    }

    pub fn tick(&mut self, g: &Game<'_>, now: u64) {
        if let Self::Attached {
            handle, slot, verified, ..
        } = self
        {
            let ptr = engine::entity_from_script_handle(handle.0);
            if ptr == 0 || Pool::Objects.slot_of(ptr) != Some(*slot) {
                viper::log!("carry: object {handle:?} gone externally");
                *self = Self::Unavailable;
            } else if !*verified {
                if let Ok(ped) = g.player().and_then(|p| p.entity().handle()) {
                    let attached = natives::carry_attached(g, *handle, ped);
                    let visible = natives::carry_visible(g, *handle);
                    let alpha = g.entity_from_handle(*handle).and_then(|e| e.alpha());
                    viper::log!("carry: next heartbeat {handle:?} attached={attached:?} visible={visible:?} alpha={alpha:?}");
                    *verified = true;
                    if attached == Some(false) {
                        self.clear(g, "attachment failed");
                    }
                }
            }
            return;
        }
        let Self::Waiting { since, spec, request } = self else { return };
        let mut spec = *spec;
        let hash = spec.model_hash;
        let elapsed = now.saturating_sub(*since);
        let ready = readiness(
            request.as_ref().is_some_and(|r| engine::model_request_loaded(r.0)),
            prop_id(hash).is_some_and(engine::model_loaded),
            || engine::object_model_in_use(hash).is_some(),
            elapsed,
        );
        match ready {
            Readiness::Pending => return,
            Readiness::Timeout => {
                viper::log!("carry: streaming timed out {hash:#018x} after {elapsed} ms");
                let Some(&alt) = variants(hash)
                    .iter()
                    .find(|&&h| prop_id(h).is_some_and(|id| engine::model_loaded(id) || engine::object_model_in_use(h).is_some()))
                else {
                    *self = Self::Unavailable;
                    return;
                };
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
        let pos = me.ahead(1.0)?;
        let heading = me.heading()?;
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
        let dispatched = natives::attach_carry_prop(g, handle, ped, bone, spec.offset, spec.rot_deg);
        let attached = natives::carry_attached(g, handle, ped);
        viper::log!(
            "interactive-mechanic: spawned carry prop '{}' ({:#018x}) dispatched={dispatched} attached={attached:?}",
            spec.prop_name,
            spec.model_hash
        );
        let mut visual = Self::Attached {
            handle,
            slot,
            verified: false,
            _request: request,
        };
        if !dispatched {
            visual.clear(g, "attach dispatch failed");
        }
        Ok(visual)
    }

    pub fn clear(&mut self, g: &Game<'_>, reason: &str) {
        match self {
            Self::Attached { handle, slot, .. } => {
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
        assert_eq!(readiness(false, true, || panic!(), 0), Readiness::Store);
        assert_eq!(readiness(true, false, || panic!(), STREAM_TIMEOUT_MS), Readiness::Request);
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
}
