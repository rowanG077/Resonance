//! Decode Steam model geometry directly into the common GLB/scene representation.
use crate::{package, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_importer::character_models::unique_joint_names;
use std::collections::{BTreeMap, BTreeSet};
mod appearance;
mod bindings;
mod glb;
mod material;
mod mesh;
mod outline;
mod skeleton;
mod texture_stages;
mod write;
pub(crate) use appearance::{npc_appearance, party_appearance};
pub(super) use material::Materials;
pub(super) use mesh::Mesh;
pub(super) use skeleton::Node;
pub(crate) use write::{cook, cook_on_rig, cook_with_textures, face_textures};

#[derive(PartialEq)]
pub struct Rig {
    pub nodes: Vec<Node>,
    pub animation_bindings: BTreeSet<(u32, u32)>,
}

pub struct Model {
    pub rig: Rig,
    pub meshes: Vec<Mesh>,
    pub materials: Materials,
}

impl Model {
    /// Sort by group first, then by depth and draw index.
    /// Keep mesh slots stable and preserve descriptor order within each group.
    pub(crate) fn order_by_group(&self, part: &mut resonance_content::ScenePart) {
        let mut draws: Vec<_> = self
            .meshes
            .iter()
            .filter(|mesh| !mesh.indices.is_empty())
            .zip(&mut part.materials)
            .collect();
        draws.sort_by_key(|(mesh, _)| mesh.draw_group);
        for (rank, (_, material)) in draws.into_iter().enumerate() {
            material.draw_order = rank as u32;
        }
    }

    /// The plain and alpha-tested effect techniques use RGB128 for white.
    /// Character techniques, also used on some equipment, use full-range RGB.
    pub(crate) fn uses_half_range_color(&self) -> bool {
        self.meshes
            .iter()
            .filter(|m| !m.indices.is_empty())
            .all(|m| {
                matches!(
                    self.materials.records[usize::from(m.material)].technique,
                    Some(0x8000_0004 | 0x8000_0044)
                )
            })
    }
}

impl Rig {
    pub fn joint_names(&self) -> Vec<String> {
        let mut names = self
            .nodes
            .iter()
            .map(|n| canonical_joint_name(&n.name))
            .collect::<Vec<_>>();
        unique_joint_names(names.iter_mut());
        names
    }

    /// Some actors hide an entire accessory family until a script or preview
    /// selects individual parts. Scenery can use the same names for visible roots.
    pub(crate) fn hidden_geometry(&self, accessory_prefix: Option<&str>) -> Vec<String> {
        self.nodes
            .iter()
            .zip(self.joint_names())
            .filter_map(|(node, name)| {
                let accessory = accessory_prefix.is_some_and(|prefix| {
                    node.name
                        .get(..prefix.len())
                        .is_some_and(|name| name.eq_ignore_ascii_case(prefix))
                });
                (!node.visible || attachment_marker(&name) || accessory).then_some(name)
            })
            .collect()
    }

    pub fn read(descriptor: &[u8]) -> Result<Self> {
        let source = Reader(descriptor);
        Self::from_sections(&source, &sections(&source)?)
    }

    fn from_sections(source: &Reader<'_>, sections: &[usize; 12]) -> Result<Self> {
        let pose = bindings::read(source, sections[11])?;
        Ok(Self {
            nodes: skeleton::read(source, sections[0], &pose)?,
            animation_bindings: pose.channels.into_iter().collect(),
        })
    }
}

fn attachment_marker(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 4
        && bytes[..2].eq_ignore_ascii_case(b"KK")
        && bytes[2..4].iter().all(u8::is_ascii_digit)
        && (bytes.len() == 4 || bytes[4] == b'_')
}

/// Reuse the GC semantic dictionary. Only source spelling is case folded, and
/// conflicting meanings in a folded group never select an arbitrary target.
pub(crate) fn canonical_joint_name(name: &str) -> String {
    use std::sync::LazyLock;
    // Widths are part of the exact hinge labels used by field scripts.
    if name.starts_with("DOOR")
        && name.contains("_AUTO")
        && let Some((hinge, width)) = name.split_once("_W")
    {
        let width = width.replace("X2D_", "-").replace('E', "e");
        return format!("{hinge}_W{width}");
    }
    static ALIASES: LazyLock<BTreeMap<String, String>> =
        LazyLock::new(|| serde_json::from_str(include_str!("model/joint-names.json")).unwrap());
    use resonance_importer::catalogue::JOINTS as NAMES;
    static FOLDED: LazyLock<BTreeMap<String, Option<&'static str>>> =
        LazyLock::new(|| casefold_names(&NAMES));
    let name = ALIASES
        .get(&name.to_ascii_uppercase())
        .map_or(name, String::as_str);
    if let Some(target) = NAMES.get(name) {
        return target.clone();
    }
    if let Some(&Some(target)) = FOLDED.get(&name.to_ascii_uppercase()) {
        return target.to_owned();
    }
    // GC publishes the attachment prefix as kk. Keep the native slot and suffix.
    if attachment_marker(name) {
        format!("kk{}", &name[2..])
    } else {
        name.to_owned()
    }
}

fn casefold_names(names: &BTreeMap<String, String>) -> BTreeMap<String, Option<&str>> {
    let mut folded = BTreeMap::new();
    for (name, target) in names {
        let target = Some(target.as_str());
        let entry = folded.entry(name.to_ascii_uppercase()).or_insert(target);
        if *entry != target {
            *entry = None;
        }
    }
    folded
}

#[cfg(test)]
mod joint_tests {
    use super::*;

    #[test]
    fn steam_source_spellings_use_gc_semantic_joints_without_renaming_unknowns() {
        for (source, target) in [
            ("BONE_ATAMA", "head"),
            ("BONE_SEBONE01", "spine-01"),
            ("BONE_KATA_R", "shoulder-right"),
            ("Bone_ude01_R", "arm-01-right"),
            ("HIDE04_A", "hide04_a"),
            ("WORLD2", "world2"),
            ("PA00_ARM_R", "PA00_Arm_R"),
            ("PA01_ARM_R", "PA01_Arm_R"),
            ("PA02_ARM_L", "PA02_Arm_L"),
            ("PA03_ARM_L", "PA03_Arm_L"),
            ("KK00", "kk00"),
            ("KK00_BE19_00", "kk00_BE19_00"),
            ("KK02_WEP1_L", "kk02_WEP1_L"),
            ("KK06_HANE", "kk06_Hane"),
            ("KK00_TUE", "kk00_TUE"),
            ("KK00NotAnAttachment", "KK00NotAnAttachment"),
            ("KK0X_Other", "KK0X_Other"),
            ("UntouchedNativeThing", "UntouchedNativeThing"),
        ] {
            assert_eq!(canonical_joint_name(source), target);
        }
        let mut names = ["BONE_ATAMA", "head", "head-2"].map(canonical_joint_name);
        unique_joint_names(names.iter_mut());
        assert_eq!(names, ["head", "head-3", "head-2"]);
        let mut names = ["KK00_Marker", "kk00_Marker"].map(canonical_joint_name);
        unique_joint_names(names.iter_mut());
        assert_eq!(names, ["kk00_Marker", "kk00_Marker-2"]);
    }

    #[test]
    fn ambiguous_casefolds_have_no_implicit_target() {
        let names = [
            ("Bone".into(), "first".into()),
            ("BONE".into(), "second".into()),
        ]
        .into();
        assert_eq!(casefold_names(&names)["BONE"], None);
    }
}

impl Model {
    pub(crate) fn read(archive: &Source, name: &str) -> Result<Self> {
        let descriptor = archive.require(name)?;
        let dependencies = package::dependencies(&descriptor)?;
        let payload_name = dependencies.first().context("model has no payload")?;
        let payload = archive.require(payload_name)?;
        let source = Reader(&descriptor);
        let sections = sections(&source)?;
        ensure!(
            payload_name.to_ascii_lowercase().ends_with(".tomdlp_p"),
            "Steam model has no geometry payload binding"
        );
        let rig = Rig::from_sections(&source, &sections)?;
        let mut materials = material::read(&source, sections[7])?;
        write::bind_parameters(archive, name, &mut materials)?;
        for texture in &materials.textures {
            let descriptor = format!("{}.totexb_d", texture.name);
            ensure!(
                dependencies
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&descriptor)),
                "material texture {descriptor} is absent from model dependencies"
            );
        }
        let meshes = mesh::read(
            &source,
            sections[6],
            &payload,
            &rig.nodes,
            materials.records.len(),
        )?;
        Ok(Self {
            rig,
            meshes,
            materials,
        })
    }
}

fn sections(source: &Reader<'_>) -> Result<[usize; 12]> {
    ensure!(
        source.0.get(12..16) == Some(b"BLDM") && source.word(16)? == 210,
        "unsupported Steam model descriptor"
    );
    let mut sections = [0; 12];
    for (i, section) in sections.iter_mut().enumerate() {
        *section = source.relative(20 + i * 4)?;
        ensure!(
            (68..source.0.len()).contains(section),
            "model section exceeds descriptor"
        );
    }
    Ok(sections)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn word(&self, at: usize) -> Result<u32> {
        pe::word(self.0, at)
    }
    fn half(&self, at: usize) -> Result<u16> {
        pe::half(self.0, at)
    }
    fn signed(&self, at: usize) -> Result<i16> {
        Ok(self.half(at)? as i16)
    }
    fn relative(&self, at: usize) -> Result<usize> {
        at.checked_add(self.word(at)? as usize)
            .context("Steam model pointer overflow")
    }
    fn slice(&self, at: usize, length: usize) -> Result<&'a [u8]> {
        self.0
            .get(at..)
            .and_then(|bytes| bytes.get(..length))
            .context("Steam model data exceeds resource")
    }
    fn table(&self, at: usize, stride: usize) -> Result<Table> {
        let start = self.relative(at)?;
        let count = self.word(at + 4)? as usize;
        let size = count
            .checked_mul(stride)
            .context("Steam model table size overflow")?;
        ensure!(
            count <= 65536 && (count == 0 || start > at + 4),
            "invalid Steam model table"
        );
        self.slice(start, size)?;
        Ok(Table {
            start,
            count,
            stride,
        })
    }
    fn words<const N: usize>(&self, at: usize) -> Result<[u32; N]> {
        let mut values = [0; N];
        for (i, value) in values.iter_mut().enumerate() {
            *value = self.word(at + i * 4)?;
        }
        Ok(values)
    }
    fn floats<const N: usize>(&self, at: usize) -> Result<[f32; N]> {
        let values = self.words(at)?.map(f32::from_bits);
        ensure!(
            values.iter().all(|v| v.is_finite()),
            "non-finite model scalar"
        );
        Ok(values)
    }
    fn name(&self, pointer: usize) -> Result<String> {
        let name = pe::string(self.0, self.relative(pointer)?)?;
        ensure!(!name.is_empty(), "invalid Steam model label");
        Ok(name.to_owned())
    }
}

struct Table {
    start: usize,
    count: usize,
    stride: usize,
}
impl Table {
    fn at(&self, index: usize) -> usize {
        self.start + index * self.stride
    }
    fn read<T>(&self, mut row: impl FnMut(usize) -> Result<T>) -> Result<Vec<T>> {
        (0..self.count).map(|i| row(self.at(i))).collect()
    }
}
