//! Editable, named dynamics. Joint indices exist only after model preparation.
use super::Chain;
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[symphonia_script::asset(Default, PartialEq)]
#[serde(transparent)]
pub struct Definition {
    pub chains: Vec<Chain<String>>,
}

impl Definition {
    pub fn is_empty(&self) -> bool {
        self.chains.is_empty()
    }

    /// Prepared chains and per-clip pose influences must use the same order.
    pub fn active(&self) -> impl Iterator<Item = &Chain<String>> {
        self.chains.iter().filter(|chain| chain.enabled)
    }

    pub fn has_active_chains(&self) -> bool {
        self.active().next().is_some()
    }

    /// A named root can select the alternate gain even when the corresponding
    /// simulation is disabled on this particular costume.
    pub fn animated_chains(&self, animated: &BTreeSet<&str>) -> Vec<String> {
        self.chains
            .iter()
            .filter(|chain| {
                chain
                    .joints
                    .first()
                    .is_some_and(|root| animated.contains(root.node.as_str()))
            })
            .map(|chain| chain.name.clone())
            .collect()
    }

    pub fn from_chains(chains: Vec<Chain>, names: &[String]) -> Result<Self> {
        let chains = chains
            .into_iter()
            .map(|chain| {
                chain.validate(names.len())?;
                chain.try_map(|index| Ok(names[usize::from(index)].clone()))
            })
            .collect::<Result<_>>()?;
        let definition = Self { chains };
        definition.prepare(names)?;
        Ok(definition)
    }

    /// Check declared chain shape and parameters before model geometry is selected.
    pub fn validate(&self) -> Result<()> {
        let names: BTreeSet<_> = self
            .chains
            .iter()
            .flat_map(|chain| {
                chain
                    .joints
                    .iter()
                    .map(|joint| &joint.node)
                    .chain(chain.collision_plane.iter().map(|plane| &plane.anchor))
            })
            .collect();
        self.bind(names).map(drop)
    }

    pub fn prepare(&self, names: &[String]) -> Result<Vec<Chain>> {
        self.bind(names)
    }

    fn bind<'a>(&self, names: impl IntoIterator<Item = &'a String>) -> Result<Vec<Chain>> {
        if !self.has_active_chains() {
            return Ok(vec![]);
        }
        let mut indices = BTreeMap::new();
        for (i, name) in names.into_iter().enumerate() {
            ensure!(
                indices.insert(name.as_str(), i).is_none(),
                "chain model has ambiguous joint names"
            );
        }
        let index = |name: String| -> Result<u16> {
            Ok(u16::try_from(*indices.get(name.as_str()).with_context(
                || format!("chain refers to absent joint {name}"),
            )?)?)
        };
        let mut labels = BTreeSet::new();
        self.active()
            .map(|definition| {
                requirements! {
                    "empty or duplicate chain name" =>
                        !definition.name.trim().is_empty(), labels.insert(&definition.name);
                }
                let chain = definition.clone().try_map(index)?;
                chain
                    .validate(indices.len())
                    .with_context(|| format!("chain {}", definition.name))?;
                Ok(chain)
            })
            .collect()
    }

    pub fn validate_selection(&self, selected: &[String]) -> Result<()> {
        let mut seen = BTreeSet::new();
        for name in selected {
            requirements!("unknown or duplicate pose chain {name}" =>
                seen.insert(name), self.chains.iter().any(|chain| &chain.name == name)
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn named_chains_follow_joint_reordering_and_keep_parameter_variants() -> Result<()> {
        let joints = [("root", 0.8), ("middle", 0.5), ("tip", 0.2)]
            .map(|(node, damping)| json!({"node":node,"gravity":0.333,"damping":damping}));
        let definition: Definition = crate::check::compare(json!([{
            "name":"cape-left", "joints":joints, "attraction":0.03,
            "rotation_locks":[false, true],
            "collision_plane":{"anchor":"chest","normal":[0,-1,0]}
        }]))?;
        let names = ["tip", "root", "chest", "middle"].map(String::from);
        let prepared = definition.prepare(&names)?;
        let chain = &prepared[0];
        let expected = [(1, 0.8), (3, 0.5), (0, 0.2)];
        assert_eq!(chain.joints.len(), expected.len());
        for (joint, (node, damping)) in chain.joints.iter().zip(expected) {
            assert_eq!(
                (joint.node, joint.gravity, joint.damping),
                (node, 0.333, damping)
            );
        }
        let plane = chain.collision_plane.as_ref().unwrap();
        assert_eq!((plane.anchor, plane.strength), (2, 1.));
        assert_eq!(chain.rotation_locks, [false, true]);
        assert_eq!(definition.chains[0].pose_attraction, 0.2);
        crate::check::cases! { |names:&[String]| definition.validate_selection(names);
            &["cape-left".into()] => ok;
            &["cape-right".into()] => [];
            &["cape-left".into(),"cape-left".into()] => [];
        }
        assert_eq!(
            Definition::from_chains(prepared.clone(), &names)?,
            definition
        );
        let mut renamed = definition.clone();
        renamed.chains[0].joints[0].node = "cape-root".into();
        assert!(renamed.prepare(&names).is_err());
        let renamed_names = ["tip", "cape-root", "chest", "middle"].map(String::from);
        assert_eq!(renamed.prepare(&renamed_names)?, prepared);
        let mut incomplete = serde_json::to_value(&definition)?;
        let joint = incomplete[0]["joints"][1].as_object_mut().unwrap();
        joint.remove("damping");
        crate::check::cases! { serde_json::from_value::<Definition>;
            incomplete => [];
            json!({"chains":[]}) => [];
        }
        let mut broken = definition.clone();
        broken.chains.push(broken.chains[0].clone());
        assert!(broken.prepare(&names).is_err());
        crate::check::reject_changes::<crate::SceneClip>(
            &json!({"motion":"pose.glb","resource_slot":12}),
            [("/secondary_pose_nodes", json!([0]))],
        );
        Ok(())
    }

    #[test]
    fn model_mods_change_named_dynamics_and_leave_captured_definitions_intact() -> Result<()> {
        use crate::library::tests::Fixture;
        let fixture = Fixture::new();
        let package = fixture.packages(["hair-wind"])?;
        let key = crate::field::document::ModelKey::new("models/field/test")?;
        let path = key.entry_path();
        let model = json!({"parts":[{"resource":0,"mesh":"models/field/test/body.glb","textures":[],"materials":[],
            "secondary_motion":[{"name":"hair","joints":[{"node":"root","gravity":0.4,"damping":0.8},{"node":"tip","gravity":0.4,"damping":0.8}]}],
            "clips":[{"motion":"models/field/test/pose.glb","resource_slot":12,"pose_chains":["hair"]}]
        }]});
        fixture.base(&path, &model);
        let mesh = "models/field/test/body.glb";
        fixture.put(
            "base",
            mesh,
            crate::check::geometry(json!([
                {"name":"root","children":[1],"extras":{"resonance_bone":0}},
                {"name":"tip","extras":{"resonance_bone":1}}
            ]))?,
        );
        let capture = |mods: &[&str]| -> Result<_> {
            let mut selected = fixture.snapshot(mods)?;
            let model = selected.capture_resource(&key)?;
            assert!(
                !selected.contains_key(mesh),
                "metadata admission must not read model geometry"
            );
            Ok((selected, model))
        };
        let (mut captured, mut old) = capture(&[])?;
        let mut changed = model;
        changed["parts"][0]["secondary_motion"][0]["joints"][1]["gravity"] = json!(-0.4);
        changed["parts"][0]["secondary_motion"][0]["pose_attraction"] = json!(0.7);
        fixture.publish("hair-wind", &path, &changed);
        let (mut selected, mut new) = capture(&["hair-wind"])?;
        let names = ["root", "tip"].map(String::from);
        for (snapshot, model, gravity) in [
            (&mut captured, &mut old, 0.4),
            (&mut selected, &mut new, -0.4),
        ] {
            let part = &mut model.parts[0];
            assert_eq!(
                part.secondary_motion.prepare(&names)?[0].joints[1].gravity,
                gravity
            );
            part.prepare_bones(&snapshot.read(mesh, 4096)?)?;
            model.validate()?;
        }
        let part = &new.parts[0];
        part.secondary_motion
            .validate_selection(&part.clips[0].pose_chains)?;
        let retained = captured.capture_resource(&key)?;
        crate::observe!("current and captured hair settings";
            part.secondary_motion.chains[0].pose_attraction => 0.7;
            retained.parts[0].secondary_motion => old.parts[0].secondary_motion;
        );
        changed["parts"][0]["secondary_motion"][0]["joints"][1]["node"] = json!("absent");
        let open = |changed: &serde_json::Value| {
            fixture.publish("hair-wind", &path, &changed);
            fixture.open_packages(&package)
        };
        let invalid = open(&changed)?;
        let mut invalid = invalid.snapshot();
        let mut model = invalid.capture_resource(&key)?;
        model.parts[0].prepare_bones(&invalid.read(mesh, 4096)?)?;
        assert!(
            model.validate().is_err(),
            "selected GLB must reject absent joints"
        );
        changed["parts"][0]["secondary_motion"][0]["joints"][1]["gravity"] = json!(101);
        assert!(
            open(&changed).is_err(),
            "invalid dynamics must fail metadata admission"
        );
        Ok(())
    }
}
