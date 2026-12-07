//! Scene sampling consumes an explicit opacity binding in the shared format.
use crate::prelude::*;
use resonance_content::battle_effect::{
    declaration::Declaration, document::Definition, visual::ParticleTexture,
};

pub(crate) fn bind(bank: &mut Definition) -> Result<()> {
    for declaration in &mut bank.actors {
        let Declaration::Particle { visual, .. } = declaration else {
            continue;
        };
        if visual.scene_sample.is_none() {
            continue;
        }
        let ParticleTexture::Atlas { slot, dual, .. } = &mut visual.texture else {
            bail!("scene sampler has no opacity atlas");
        };
        let textures = bank
            .art
            .as_mut()
            .context("scene sampler has no artwork")?
            .textures
            .get_mut(slot)
            .context("scene sampler opacity atlas is unbound")?;
        ensure!(!textures.is_empty(), "scene sampler opacity atlas is empty");
        if textures.len() == 1 {
            // Packed RGBA pages already contain the native coverage in A.
            // The shared scene-sampling pass reads only mask.a, independently
            // of its scene color; sharing these bytes does not apply alpha twice.
            textures.push(textures[0].clone());
        }
        requirements!("scene sampler needs one color and one opacity binding" =>
            textures.len() == 2
        );
        *dual = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::{
        battle_effect::{EffectTexture, document::Artwork},
        font::UiTexture,
    };
    use std::collections::BTreeMap;

    #[test]
    fn scene_sampler_retains_the_alpha_binding_without_changing_other_draws() -> Result<()> {
        let sampler: Declaration = serde_json::from_value(serde_json::json!({
            "kind":"particle", "template":{"state":{"geometry":{"Size":{"value":[1.,1.,1.]}},"colors":[[128,128,128,255],[0,0,0,0]],"uv":[1,1,2,2]}},
            "visual":{"geometry":{"kind":"quad"},"orientation":"world","scene_sample":[12,12],"texture":{"kind":"atlas","slot":"bank-0","palette_set":1},"blend":"alpha"}
        }))?;
        let mut ordinary = sampler.clone();
        if let Declaration::Particle { visual, .. } = &mut ordinary {
            visual.scene_sample = None;
        }
        use resonance_content::battle_effect::Palette;
        let mask = UiTexture {
            path: "mask.ktx2".into(),
            width: 4,
            height: 4,
        };
        let texture = EffectTexture {
            images: vec![mask.into()],
            sampler: Default::default(),
            palette_sets: vec![Palette::Choices(Vec::new()), Palette::Constant(0)],
        };
        let mut bank: Definition = Definition {
            programs: Vec::new(),
            template_names: vec!["sampler".into(), "ordinary".into()],
            document: None,
            actors: vec![sampler, ordinary.clone()],
            art: Some(Artwork {
                textures: BTreeMap::from([(0, vec![texture.clone()]), (6, vec![texture.clone()])]),
                models: Default::default(),
            }),
        };
        let uv = bank.actors[0].template()?.state.uv;
        bind(&mut bank)?;
        bind(&mut bank)?;
        assert!(bank.actors[0].particle_visual()?.texture.dual());
        assert_eq!(bank.actors[0].template()?.state.uv, uv);
        assert_eq!(bank.actors[1], ordinary);
        let art = bank.art.context("missing artwork")?;
        observe!(art.textures[&0] => [texture.clone(), texture], art.textures[&6].len() => 1);
        Ok(())
    }
}
