//! Character and enemy chain metadata and pose ownership in the shared renderer.
use crate::{animation::Animation, model::Rig};
use anyhow::Result;
use resonance_content::{animation::Skeleton, secondary_motion::Definition};
use std::collections::{BTreeMap, BTreeSet};

// Steam uppercases labels and escapes signs in embedded decimal parameters.
// Decode only the tags still present. Cooked joints retain their model names.
fn source_name(name: &str) -> String {
    if !name.starts_with("AB_") {
        return name.to_owned();
    }
    name.to_ascii_lowercase()
        .replace("x2d_", "-")
        .replace("x2b_", "+")
        .replace("ab_root", "AB_ROOT")
        .replace("ab_", "AB_")
        .replace("_fp_", "_FP_")
        .replace("_nr_", "_NR_")
        .replace("_dt", "_Dt")
        .replace("_bb", "_Bb")
        .replace("_pow", "_Pow")
}

pub(super) fn bind_actor(rig: &Rig, skeleton: &Skeleton, glb: &[u8]) -> Result<Definition> {
    if !rig.nodes.iter().any(|n| n.name.starts_with("AB_ROOT")) {
        return Ok(Definition::default());
    }
    let names = rig
        .nodes
        .iter()
        .map(|node| source_name(&node.name))
        .collect::<Vec<_>>();
    let json = resonance_asset_writer::gltf::glb_json(glb)?;
    let friendly = skeleton
        .bones
        .iter()
        .map(|bone| bone.name.clone())
        .collect::<Vec<_>>();
    resonance_importer::bind_character_dynamics(&json, &names, &friendly)
}

pub(super) fn pose_chains(animation: &Animation, rig: &Rig, dynamics: &Definition) -> Vec<String> {
    if dynamics.chains.is_empty() {
        return Vec::new();
    }
    let roots = rig
        .nodes
        .iter()
        .filter(|node| node.name.starts_with("AB_ROOT"))
        .zip(&dynamics.chains)
        .map(|(node, chain)| (node.binding, &chain.name))
        .collect::<BTreeMap<_, _>>();
    animation
        .targets
        .iter()
        .filter(|target| {
            matches!(target.kind, 3 | 0x10014 | 0x20003)
                && animation.curves[target.curve].times.len() > 2
        })
        .filter_map(|target| roots.get(&target.binding).map(|name| (*name).clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_source_projection_decodes_only_present_parameters() {
        assert_eq!(
            source_name("AB_ROOT_FP_01_KAMI03_R_POW0E204_DTX2D_0E3_BB0E6"),
            "AB_ROOT_FP_01_kami03_r_Pow0e204_Dt-0e3_Bb0e6"
        );
        assert_eq!(source_name("AB_ROOT_FP_01_KATA_L"), "AB_ROOT_FP_01_kata_l");
    }
}
