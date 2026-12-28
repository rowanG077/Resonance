//! Script-selected scenery motions bind to the same native rig as its default clip.
use super::*;
use crate::{
    animation::{Animation, Clips},
    model,
};
use resonance_content::field::document::Scene;

#[derive(Default)]
pub(crate) struct Scenery {
    rigs: BTreeMap<String, (model::Rig, Skeleton)>,
    files: BTreeMap<(String, String), String>,
    missing: BTreeSet<String>,
    added: usize,
    retained: usize,
}

impl Scenery {
    pub fn bind(
        &mut self,
        source: &Source,
        library: &Path,
        field: &mut FieldActors<'_>,
        package: &Package<'_>,
        motions: &BTreeMap<u32, String>,
        animations: &BTreeMap<String, Animation>,
    ) -> Result<()> {
        let root = field.root;
        let bank = package
            .reference(7)?
            .filter(|name| name.to_ascii_lowercase().ends_with(".bin"));
        if motions.is_empty() && bank.is_none() {
            return Ok(());
        }
        let path = format!("{root}/scene.jsonc");
        let mut scene: Scene = read_json(library, &path)?;
        let mut changed = false;
        if let Some(name) = bank {
            let bytes = source.require(name)?;
            let bank = Package::parse(&bytes)?;
            if bank.len() > 1 {
                self.retained +=
                    legacy::motions(library, root, &bank, &mut field.actors, &mut scene)?;
                changed = true;
            }
        }
        let mut clips = BTreeMap::new();
        for (&resource, name) in motions {
            let motion_key = name.to_ascii_lowercase();
            let Some(animation) = animations.get(&motion_key) else {
                self.missing.insert(name.clone());
                continue;
            };
            for part in &mut scene.parts {
                let descriptor = package
                    .reference(usize::from(part.resource))?
                    .context("scenery has no source descriptor")?;
                if !self.rigs.contains_key(descriptor) {
                    let rig = model::Rig::read(&source.require(descriptor)?)?;
                    let skeleton = Skeleton::from_glb(&read(&library.join(&part.mesh))?)?;
                    self.rigs.insert(descriptor.into(), (rig, skeleton));
                }
                let (rig, skeleton) = &self.rigs[descriptor];
                if animation.binding(rig) == crate::animation::Binding::Unmatched {
                    continue;
                }
                let key = (motion_key.clone(), descriptor.to_ascii_lowercase());
                let motion = if let Some(path) = self.files.get(&key) {
                    path.clone()
                } else {
                    let bank = clips.entry(part.resource).or_insert_with_key(|id| {
                        Clips::new(format!("{root}/motions/scenery-{id}"))
                    });
                    let clip = animation.bind_scenery(rig, skeleton)?;
                    let path = bank.push(&format!("event-{resource:08x}"), &clip, skeleton)?;
                    self.files.insert(key, path.clone());
                    path
                };
                part.reset_pose = true;
                part.clips.retain(|clip| {
                    clip.animation_resource != Some(resource) || clip.resource_slot != 12
                });
                part.clips.push(clip(motion, 12, Some(resource)));
                changed = true;
                self.added += 1;
            }
        }
        for bank in clips.into_values() {
            bank.write(library)?;
        }
        if changed {
            output::json(&library.join(path), &scene)?;
        }
        Ok(())
    }

    pub fn report(self) {
        eprintln!("  Retained field motions: {} banks", self.retained);
        eprintln!(
            "  Scenery event motions: {} bindings, {} shared clips",
            self.added,
            self.files.len()
        );
        for name in self.missing {
            eprintln!("  Scenery event source is absent: {name}");
        }
    }
}
