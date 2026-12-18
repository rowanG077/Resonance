//! Cook named hair, scarf, and clothing chains into joint dynamics.
mod names;
mod tuning;
use anyhow::{Context, Result, ensure};
pub(crate) use names::chain_name;
use resonance_content::secondary_motion::{Chain, Definition, Joint};
use serde_json::Value;

/// Native chain-root labels paired with the same readable names written to model.json.
pub(crate) fn chain_roots(raw_names: &[String]) -> Vec<(String, String)> {
    let mut used = std::collections::BTreeSet::new();
    raw_names
        .iter()
        .filter(|name| name.starts_with("AB_ROOT"))
        .map(|name| (name.clone(), chain_name(name, &mut used)))
        .collect()
}

pub(crate) fn tag_value(name: &str, tag: &str) -> Result<Option<f32>> {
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
pub(crate) fn read_chain<'a>(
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
    let gravity = parameter(root_name, "_Dt")?.unwrap_or(1.2);
    let damping = parameter(root_name, "_Bb")?.unwrap_or(0.1);
    let mut attraction = 0.019;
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

pub(crate) fn bind(
    model: &str,
    gltf: &Value,
    names: &[String],
    friendly: &[String],
) -> Result<Definition> {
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
        let mut chain = read_chain(index, name, |node| {
            let name = names.get(node).context("chain joint outside skeleton")?;
            let child = nodes[node]["children"].as_array().and_then(|c| c.first());
            let child = match child {
                Some(child) => Some(child.as_u64().context("invalid chain child")?.try_into()?),
                None => None,
            };
            Ok((name, child))
        })?;
        tuning::apply(model, &mut chain, names)?;
        chains.push((chain_name(name, &mut used), chain));
    }
    Definition::from_chains(chains, friendly)
}
