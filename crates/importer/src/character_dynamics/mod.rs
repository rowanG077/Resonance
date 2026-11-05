//! Character and enemy chain metadata and pose ownership in the shared renderer.
mod names;
use crate::{animation::Animation, model::Rig};
use anyhow::{Context, Result, ensure};
use names::chain_name;
use resonance_content::secondary_motion::{Chain, Joint};
use resonance_content::{animation::Skeleton, secondary_motion::Definition};
use serde_json::Value;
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
    let json = resonance_formats::gltf::glb_json(glb)?;
    let friendly = skeleton
        .bones
        .iter()
        .map(|bone| bone.name.clone())
        .collect::<Vec<_>>();
    bind(&json, &names, &friendly)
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

fn tag_value(name: &str, tag: &str) -> Result<Option<f32>> {
    let Some((_, value)) = name.split_once(tag) else {
        return Ok(None);
    };
    let value: String = value
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | 'e' | '.'))
        .map(|c| if c == 'e' { '.' } else { c })
        .collect();
    let value: f32 = value.parse().context("invalid embedded chain parameter")?;
    ensure!(value.is_finite(), "nonfinite embedded chain parameter");
    Ok(Some(value))
}

/// Decode the joint tags and follow the child selected by the model's hierarchy.
fn read_chain<'a>(
    mut node: usize,
    root_name: &str,
    mut joint: impl FnMut(usize) -> Result<(&'a str, Option<usize>)>,
) -> Result<Chain> {
    let mut chain = Chain {
        joints: Vec::new(),
        attraction: 0.,
        preserve_rotation: false,
        rotation_locks: [false; 2],
        collision_plane: None,
    };
    // Zero tags inherit the root or preceding value in an articulated chain.
    let parameter = |name: &str, tag: &str| {
        Ok::<_, anyhow::Error>(tag_value(name, tag)?.filter(|value| *value != 0.))
    };
    let gravity = parameter(root_name, "_Dt")?.unwrap_or_default();
    let damping = parameter(root_name, "_Bb")?.unwrap_or_default();
    let mut attraction = 0.;
    let mut follows_pose = false;
    loop {
        ensure!(
            chain.joints.len() < 128 && !chain.joints.iter().any(|j| usize::from(j.node) == node),
            "cyclic or oversized bone chain"
        );
        let (name, child) = joint(node)?;
        chain.joints.push(Joint {
            node: node.try_into()?,
            gravity: parameter(name, "_Dt")?.unwrap_or(gravity),
            damping: parameter(name, "_Bb")?.unwrap_or(damping),
        });
        attraction = parameter(name, "_Pow")?.unwrap_or(attraction);
        follows_pose |= name.contains("_FP_");
        chain.preserve_rotation |= name.contains("_NR_");
        let Some(next) = child else { break };
        node = next;
    }
    chain.attraction = if follows_pose { attraction } else { 0. };
    Ok(chain)
}

pub fn bind(gltf: &Value, names: &[String], friendly: &[String]) -> Result<Definition> {
    ensure!(
        names.len() == friendly.len(),
        "native and cooked skeletons differ"
    );
    let nodes = gltf["nodes"].as_array().context("chain skeleton")?;
    ensure!(nodes.len() >= names.len(), "incomplete chain skeleton");
    let mut used = std::collections::BTreeSet::new();
    let mut chains = Vec::new();
    for (index, name) in names
        .iter()
        .enumerate()
        .filter(|(_, name)| name.starts_with("AB_ROOT"))
    {
        let chain = read_chain(index, name, |node| {
            let name = names.get(node).context("chain joint outside skeleton")?;
            let child = nodes[node]["children"].as_array().and_then(|c| c.first());
            let child = match child {
                Some(child) => Some(child.as_u64().context("invalid chain child")?.try_into()?),
                None => None,
            };
            Ok((name, child))
        })?;
        chains.push((chain_name(name, &mut used), chain));
    }
    let mut definition = Definition::from_chains(chains, friendly)?;
    // Keep the hierarchy and authored tracks even when a port has stripped
    // some coefficients. Only simulate roots with a complete motion profile.
    let roots = names.iter().filter(|name| name.starts_with("AB_ROOT"));
    for (chain, root) in definition.chains.iter_mut().zip(roots) {
        chain.enabled = root.contains("_Dt")
            && root.contains("_Bb")
            && (!root.contains("_FP_") || root.contains("_Pow"));
    }
    Ok(definition)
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
