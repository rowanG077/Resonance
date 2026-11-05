//! Native material atlas roles lower to the existing character selectors.
use super::*;
use crate::{source::Source, texture};
use resonance_content::{AppearanceTextures, AtlasChannel};

pub(crate) fn party_appearance(materials: &Materials) -> Result<AppearanceTextures> {
    let mut roles = atlas_roles(materials)?;
    // Raine's added costume omits role tags but retains unique standard face
    // atlas dimensions. Ambiguity remains an import error.
    for (role, size) in roles[..2].iter_mut().zip([[128, 1024], [256, 1024]]) {
        if role.is_none() {
            let matches = materials
                .textures
                .iter()
                .enumerate()
                .filter_map(|(index, texture)| (texture.size == size).then_some(index))
                .collect::<Vec<_>>();
            ensure!(matches.len() == 1, "missing or ambiguous party face atlas");
            *role = Some(matches[0]);
        }
    }
    Ok(channels(roles, materials))
}

pub(crate) fn npc_appearance(
    source: &Source,
    package: &str,
    materials: &Materials,
) -> Result<Option<AppearanceTextures>> {
    let own = tagged_appearance(materials)?;
    if own.is_some() {
        return Ok(own);
    }
    // These shared NPCs lost their atlas tags. Their field copies retain
    // them, including the body palette selected by the Altamira script.
    let peer = match package {
        "npc_all_b071.pac" => "thu_d00_b000_b005_OBJ000.TOMDLB_D",
        "npc_all_b110.pac" => "tri_i00_01_b000_b000_OBJ000.TOMDLB_D",
        "npc_all_b111.pac" => "tri_i00_01_b000_b001_OBJ000.TOMDLB_D",
        "npc_all_b162.pac" => "mer_i04_00_b000_b000_OBJ000.TOMDLB_D",
        _ => return untagged_appearance(package, materials),
    };
    let mut tagged = write::read_materials(source, peer)?;
    ensure!(
        materials.textures.len() == tagged.textures.len(),
        "{package} and {peer} have different texture counts"
    );
    let payload = |name: &str| {
        let descriptor = source.require(&format!("{name}.totexb_d"))?;
        source.require(&texture::Descriptor::read(&descriptor)?.payload)
    };
    for (local, other) in materials.textures.iter().zip(&mut tagged.textures) {
        ensure!(
            payload(&local.name)? == payload(&other.name)?,
            "{package} and {peer} have different textures"
        );
        other.size = local.size;
    }
    tagged_appearance(&tagged)
}

fn tagged_appearance(materials: &Materials) -> Result<Option<AppearanceTextures>> {
    let roles = atlas_roles(materials)?;
    Ok(roles
        .iter()
        .any(Option::is_some)
        .then(|| channels(roles, materials)))
}

// These packages have no tagged copy. Their lower and upper face meshes
// sample one eighth and one sixteenth of the respective color textures.
// Only restore those known slots, including the body palettes where present.
fn untagged_appearance(package: &str, materials: &Materials) -> Result<Option<AppearanceTextures>> {
    let atlas = |index: usize, size: [u32; 2]| -> Result<Option<usize>> {
        ensure!(
            materials
                .textures
                .get(index)
                .is_some_and(|t| t.size == size)
                && materials
                    .records
                    .iter()
                    .flat_map(|m| &m.textures)
                    .any(|slot| usize::from(slot.texture) == index),
            "{package} missing expected atlas at texture {index}"
        );
        Ok(Some(index))
    };
    let eyes = |index| atlas(index, [64, 512]);
    let mouth = |index| atlas(index, [64, 256]);
    let (eyes, mouth, variant) = match package {
        // Heimdall's translucent actor uses the second texture stage.
        "npc_all_b002.pac" | "npc_all_b034.pac" => (eyes(1)?, mouth(0)?, None),
        // Luna's upper face has eight cells, incompatible with the eye selector.
        "npc_all_b077.pac" => (None, mouth(1)?, None),
        "npc_all_b114.pac" | "isa_t02_b000_b002.pac" | "npc_all_b311.pac" => {
            (eyes(2)?, mouth(1)?, None)
        }
        "npc_all_b167.pac" => (eyes(1)?, mouth(0)?, atlas(2, [256, 512])?),
        "_kanemaru_b000_b000.pac" => (eyes(2)?, mouth(1)?, atlas(0, [128, 512])?),
        "_miya_b000_b001.pac" => (eyes(2)?, mouth(1)?, atlas(0, [128, 256])?),
        // Hot Spring spawns these party costumes through the NPC bank.
        "npc_all_b339.pac" => (atlas(3, [128, 1024])?, atlas(1, [256, 1024])?, None),
        "npc_all_b340.pac" | "npc_all_b343.pac" | "npc_all_b344.pac" => {
            (atlas(1, [128, 1024])?, atlas(0, [256, 1024])?, None)
        }
        "npc_all_b341.pac" | "npc_all_b342.pac" | "npc_all_b345.pac" => {
            (atlas(3, [128, 1024])?, atlas(2, [256, 1024])?, None)
        }
        // This NPC copy has Raine's fifth costume mesh and the same untagged atlases.
        "npc_all_b376.pac" => (atlas(0, [128, 1024])?, atlas(2, [256, 1024])?, None),
        _ => return Ok(None),
    };
    Ok(Some(channels([eyes, mouth, variant, None], materials)))
}

pub(super) fn atlas_roles(materials: &Materials) -> Result<[Option<usize>; 4]> {
    let mut roles = [None; 4];
    for material in &materials.records {
        let role = material.role;
        if !(1..=4).contains(&role) {
            continue;
        }
        // The native MXD extension byte0x62 assigns eyes, mouth, body variant
        // and costume/Exsphere roles. Resolve the live material assignment;
        // old embedded texture indices can be stale in alternate costumes.
        let texture = usize::from(
            material
                .textures
                .iter()
                .find(|slot| slot.kind == 0)
                .context("atlas material has no color texture")?
                .texture,
        );
        let target = &mut roles[usize::from(role - 1)];
        ensure!(
            target.is_none_or(|previous| previous == texture),
            "conflicting atlas role"
        );
        *target = Some(texture);
    }
    Ok(roles)
}

fn channels(roles: [Option<usize>; 4], materials: &Materials) -> AppearanceTextures {
    let variant = roles[2].and_then(|texture| {
        let [width, height] = materials.textures[texture].size;
        let frames = match (width == 128, height) {
            (true, 256) | (false, 512) => 2,
            (true, 512) | (false, 1024) => 4,
            _ => return None,
        };
        Some(AtlasChannel { texture, frames })
    });
    AppearanceTextures {
        eyes: roles[0],
        mouth: roles[1],
        variant,
        costume: roles[3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untagged_npc_does_not_infer_face_channels_from_dimensions() -> Result<()> {
        let texture = |size| material::Texture {
            name: String::new(),
            size,
            alpha: [false; 256],
            wrap: [resonance_content::TextureWrap::Clamp; 2],
        };
        let materials = Materials {
            records: Vec::new(),
            textures: vec![texture([128, 1024]), texture([256, 1024])],
        };
        assert!(tagged_appearance(&materials)?.is_none());
        let party = party_appearance(&materials)?;
        assert_eq!((party.eyes, party.mouth), (Some(0), Some(1)));
        Ok(())
    }
}
