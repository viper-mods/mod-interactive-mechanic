//! Projected part artwork for runners without a resident world mesh.
//! No rendering hooks, world entities, or collision. The actual object
//! supersedes this preview immediately when its asset arrives.
use crate::{carry::follow_target, core_logic::*, natives};
use viper::textures::{ImageRect, RuntimeTexture, TextureDict};
use viper::{CameraView, Game, ScriptHandle, Vec3};
use viper_rt::math::{basis_of, forward};

const IMAGE: u32 = 0x4d454348;
const EDGE: u32 = 128;

pub struct Preview {
    spec: CarryPropSpec,
    bone: i32,
    texture: RuntimeTexture,
    ready: Option<(TextureDict, u32)>,
}

impl Preview {
    pub fn new(g: &Game<'_>, spec: CarryPropSpec) -> Option<Self> {
        let bone = natives::carry_bone(&*g.player().ok()?)?;
        let pixels = artwork(spec.model_hash)?;
        let name = alloc::format!("mech_part_{:x}", g.now_ms());
        let texture = g.create_texture(&name, EDGE, EDGE, &pixels).ok()?;
        Some(Self {
            spec,
            bone,
            texture,
            ready: None,
        })
    }

    pub fn frame(&mut self, g: &Game<'_>, ped: ScriptHandle, origin: Vec3, heading: f32) {
        if self.ready.is_none() {
            let Some(dict) = self.texture.dict(g) else { return };
            let Some(hash) = dict.textures(g).first().map(|t| t.hash) else {
                return;
            };
            self.ready = Some((dict, hash));
            viper::log!("carry: projected preview ready {:#018x}", self.spec.model_hash);
        }
        let width = if self.spec == PROP_TYRE_NEW { 0.69 } else { 1.06 };
        let rect = natives::bone_position(g, ped, self.bone)
            .and_then(|spine| follow_target(origin, spine, heading, self.spec))
            .and_then(|p| project(g.rendered_camera(), p, width));
        if let (Some((dict, hash)), Some(rect)) = (self.ready, rect) {
            let _ = g.show_image(IMAGE, dict, hash, rect);
        } else {
            g.hide_image(IMAGE);
        }
    }

    pub fn clear(self, g: &Game<'_>) {
        g.hide_image(IMAGE);
        self.texture.release(g);
    }
}

// Camera FOV is vertical. Scaleform's reference stage is 1920 x 1080.
fn project(cam: CameraView, at: Vec3, width: f32) -> Option<ImageRect> {
    let [right, front, up] = basis_of(cam.rotation);
    let delta = at - cam.position;
    let depth = delta.dot(front);
    if !delta.is_finite() || !(0.55..20.0).contains(&depth) || !(1.0..170.0).contains(&cam.fov) {
        return None;
    }
    let half = forward(cam.fov.to_radians() * 0.5);
    let scale = 540.0 * half.y / (half.x.abs() * depth);
    let size = (width * scale).min(560.0);
    let x = 960.0 + scale * delta.dot(right) - size * 0.5;
    let y = 540.0 - scale * delta.dot(up) - size * 0.5;
    (x > -size && x < 1920.0 && y > -size && y < 1080.0).then_some(ImageRect {
        x,
        y,
        width: size,
        height: size,
    })
}

// One small RGBA texture per slow carry, with transparent cutouts.
fn artwork(hash: u64) -> Option<alloc::vec::Vec<u8>> {
    let wheel = hash == PROP_TYRE_NEW.model_hash;
    let door = hash == PROP_CAR_DOOR.model_hash;
    if !wheel && !door && hash != PROP_CAR_BODY_PANEL.model_hash {
        return None;
    }
    let mut out = alloc::vec![0; (EDGE * EDGE * 4) as usize];
    for (i, pixel) in out.chunks_exact_mut(4).enumerate() {
        let x = (i % EDGE as usize) as i32 - 64;
        let y = (i / EDGE as usize) as i32 - 64;
        let steel = (136 - y).clamp(60, 200) as u8;
        let metal = [steel - 30, steel - 10, steel, 255];
        let trim = [27, 32, 39, 255];
        let color = if wheel {
            let r = x * x + y * y;
            match r {
                0..=32 => trim,
                33..=110 => metal,
                111..=1280 if x.abs().min(y.abs()) > 3 && (x.abs() - y.abs()).abs() > 4 => trim,
                111..=1560 => metal,
                1561..=2820 => [39, 43, 48, 255],
                2821..=3600 => trim,
                _ => continue,
            }
        } else if door {
            let edge = (61 - y.abs() / 10).min(60 + y * 2 / 3);
            if !(-49..=47).contains(&y) || x.abs() > edge {
                continue;
            }
            if y < -8 && y > -45 && x.abs() < edge - 5 {
                continue;
            }
            if y < -3 || (y > 36 && y < 41) || ((-49..-28).contains(&x) && (3..8).contains(&y)) {
                trim
            } else {
                metal
            }
        } else {
            let edge = 54 + y / 6;
            if y.abs() > 40 || x.abs() > edge {
                continue;
            }
            if y > 35 || x.abs() > edge - 3 {
                trim
            } else if (x.abs() - edge + 13).abs() < 2 {
                [202, 213, 218, 255]
            } else {
                metal
            }
        };
        pixel.copy_from_slice(&color);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_tracks_depth_and_clips_behind_camera() {
        let cam = CameraView {
            position: Vec3::ZERO,
            rotation: Default::default(),
            fov: 60.0,
        };
        let near = project(cam, Vec3::new(0., 3., 0.), 0.7).unwrap();
        let far = project(cam, Vec3::new(0., 6., 0.), 0.7).unwrap();
        assert_eq!(near.width, 2. * far.width);
        assert!(project(cam, Vec3::new(0., -2., 0.), 0.7).is_none());
    }

    #[test]
    fn part_previews_have_visible_pixels_and_cutouts() {
        for part in [PROP_TYRE_NEW, PROP_CAR_BODY_PANEL, PROP_CAR_DOOR] {
            let p = artwork(part.model_hash).unwrap();
            assert_eq!(p.len(), 128 * 128 * 4);
            assert!(p.chunks_exact(4).any(|c| c[3] == 255));
            assert!(p.chunks_exact(4).any(|c| c[3] == 0));
        }
        assert!(artwork(PROP_ENGINE_BLOCK.model_hash).is_none());
    }
}
