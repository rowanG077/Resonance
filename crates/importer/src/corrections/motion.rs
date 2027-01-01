//! Restore the missing cloth and hair settings on the rigs that retain their
//! animation bindings. Costumes share parameters, but can have different chains.
use resonance_content::{
    SceneMaterial, ScenePart, model_preview::ModelPreview, secondary_motion::CollisionPlane,
};

mod presets;
pub(crate) use presets::Owner;

type Rules = fn(&str) -> Option<Motion>;

struct Motion {
    gravity: f32,
    damping: f32,
    attraction: f32,
    tapered: bool,
    lock_x: bool,
    lock_y: bool,
    plane: Option<(&'static str, f32, f32, f32)>,
}

const fn motion(gravity: f32, damping: f32, attraction: f32) -> Motion {
    Motion {
        gravity,
        damping,
        attraction,
        tapered: false,
        lock_x: false,
        lock_y: false,
        plane: None,
    }
}

impl Motion {
    const fn lock_x(mut self) -> Self {
        self.lock_x = true;
        self
    }

    const fn lock_y(mut self) -> Self {
        self.lock_y = true;
        self
    }

    const fn tapered(mut self) -> Self {
        self.tapered = true;
        self
    }

    // Keep garments on the correct side of the animated torso or limb.
    const fn plane(mut self, anchor: &'static str, y: f32, offset: f32, strength: f32) -> Self {
        self.plane = Some((anchor, y, offset, strength));
        self
    }
}

fn restore(part: &mut ScenePart, rules: Rules) {
    for chain in &mut part.secondary_motion.chains {
        let Some(rule) = rules(&chain.name) else {
            continue;
        };
        chain.enabled = true;
        let (mut gravity, mut damping) = (rule.gravity, rule.damping);
        for joint in &mut chain.joints {
            joint.gravity = gravity;
            joint.damping = damping;
            // Long hair and cloth have heavier roots. Reduce gravity and drag towards the tip.
            if rule.tapered {
                gravity /= 1.2;
                damping /= 1.2;
            }
        }
        chain.attraction = rule.attraction;
        chain.rotation_locks = [rule.lock_x, rule.lock_y];
        chain.collision_plane = rule
            .plane
            .map(|(anchor, y, offset, strength)| CollisionPlane {
                anchor: anchor.into(),
                normal: [0., y, 0.],
                offset,
                strength,
            });
    }
}

// The jewel has one mesh and a dedicated texture. Other cutouts share their
// mask with the body. Draw the jewel's soft edges just before the outline.
fn blend_jewel(materials: &mut [SceneMaterial]) {
    for (index, surface) in materials.iter().enumerate() {
        if surface.alpha_cutoff != 129 || surface.blend {
            continue;
        }
        let Some(color) = &surface.color else {
            continue;
        };
        if materials.iter().enumerate().any(|(i, m)| {
            i != index && m.color.as_ref().is_some_and(|c| c.texture == color.texture)
        }) {
            continue;
        }
        let jewel = &mut materials[index];
        jewel.blend = true;
        jewel.alpha_cutoff = 1;
        jewel.draw_order = 65535;
        break;
    }
}

impl Owner {
    pub(crate) fn has_rules(self) -> bool {
        self.rules().is_some()
    }

    pub(crate) fn apply<'a>(self, parts: impl IntoIterator<Item = &'a mut ScenePart>) {
        let Some(rules) = self.rules() else {
            return;
        };
        for (index, part) in parts.into_iter().enumerate() {
            restore(part, rules);
            // Only party bodies carry jewels in the overworld.
            if index == 0 && !matches!(self, Self::World(_)) {
                blend_jewel(&mut part.materials);
            }
        }
    }

    pub(crate) fn preview(self, model: &mut ModelPreview) {
        // The body and outline share motion. Leave equipment attachments alone.
        self.apply(model.parts.iter_mut().take(2).map(|part| &mut part.scene));
    }
}

pub(crate) fn tassel(part: &mut ScenePart) {
    restore(part, |name| {
        (name == "tassel").then_some(motion(0.766, 0.333, 0.03))
    })
}
