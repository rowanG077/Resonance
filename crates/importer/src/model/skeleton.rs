use super::*;
use resonance_content::animation::Transform;

#[derive(Debug, PartialEq)]
pub struct Node {
    pub binding: u32,
    pub name: String,
    pub flags: u16,
    pub parent: Option<u16>,
    /// Authored pose-buffer values; motion deltas compose with these directly.
    pub rest: Transform,
    /// Draw eligibility, independent of the node's transform and skin weights.
    pub visible: bool,
    pub camera_facing: bool,
    pub global: [f32; 16],
    pub inverse_bind: [f32; 16],
}

#[cfg(test)]
impl Node {
    pub(crate) fn root(binding: u32, name: impl Into<String>) -> Self {
        Self {
            binding,
            name: name.into(),
            flags: 0x100,
            parent: None,
            rest: Transform::default(),
            visible: true,
            camera_facing: false,
            global: glam::Mat4::IDENTITY.to_cols_array(),
            inverse_bind: glam::Mat4::IDENTITY.to_cols_array(),
        }
    }
}

// Apply motion deltas to the original pose in section 11. Decomposing
// bind matrices can lose zero scales or change the orientation of
// mirrored axes, so preserve the original translation, rotation and scale.
pub(super) fn read(
    source: &Reader<'_>,
    section: usize,
    pose: &bindings::Pose,
) -> Result<Vec<Node>> {
    let rows = source.parallel(
        section,
        [
            (24, 4),
            (32, 4),
            (40, 8),
            (48, 4),
            (64, 64),
            (72, 64),
            (80, 2),
        ],
        "inconsistent Steam skeleton tables",
    )?;
    let count = rows.len();
    let mut camera_facing = BTreeSet::new();
    for at in source.table(section + 88, 4)? {
        if source.half(at)? == 0x13 {
            let node = usize::from(source.half(at + 2)?);
            ensure!(node < count, "camera-facing node exceeds skeleton");
            camera_facing.insert(node);
        }
    }
    // Each node has one visibility value in the pose buffer.
    // Check that its channel maps to the correct scalar slot.
    let visibility_start =
        source.word(section + 4)? as usize + usize::from(source.half(section + 12)?);
    requirements!("inconsistent Steam skeleton tables" =>
        count < u16::MAX as usize, count == pose.rest.len(), count == pose.visible.len()
    );
    let mut seen = BTreeSet::new();
    let nodes = read_rows(rows.enumerate(), |(i, columns)| {
        let [
            id,
            _parent_id,
            row,
            name,
            global,
            inverse,
            visibility_parent,
        ] = columns;
        let binding = source.word(id)?;
        let &(offset, visible) = pose
            .visible
            .get(&binding)
            .context("missing model rest visibility")?;
        requirements! {
            "Steam visibility channel differs from its skeleton pose slot" =>
                offset == visibility_start + i;
            "duplicate Steam node binding {binding}" => seen.insert(binding);
            "unsupported Steam skeleton pose remapping" =>
                source.half(row)? & 0x100 != 0, source.half(row + 2)? as usize == i,
                source.half(row + 6)? as usize == i;
        }
        let parent = source.signed(row + 4)?;
        // Visibility can have its own parent. Here it follows the transform
        // hierarchy, which glTF can preserve directly.
        ensure!(
            source.signed(visibility_parent)? == parent,
            "Steam visibility hierarchy differs from transform hierarchy"
        );
        ensure!(
            parent == -1 || (parent >= 0 && (parent as usize) < count && parent as usize != i),
            "invalid Steam node parent"
        );
        let parent = (parent >= 0).then_some(parent as u16);
        let rest = *pose
            .rest
            .get(&binding)
            .context("model transform channels differ from skeleton")?;
        let global = source.floats::<16>(global)?;
        let inverse_bind = source.floats::<16>(inverse)?;
        for values in [&global, &inverse_bind] {
            requirements!("non-affine Steam bind matrix" =>
                [3, 7, 11].iter().all(|&j| values[j].abs() < 1e-6), (values[15] - 1.).abs() < 1e-6
            );
        }
        Ok(Node {
            binding,
            name: source.name(name)?,
            flags: source.half(row)?,
            camera_facing: camera_facing.contains(&i),
            parent,
            rest,
            visible,
            global,
            inverse_bind,
        })
    })?;
    for i in 0..nodes.len() {
        let mut parent = nodes[i].parent;
        let mut depth = 0;
        while let Some(index) = parent {
            requirements!("cyclic Steam skeleton" => usize::from(index) != i, depth < nodes.len());
            parent = nodes[usize::from(index)].parent;
            depth += 1;
        }
    }
    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table<const N: usize>(
        bytes: &mut Vec<u8>,
        pointer: usize,
        content: impl IntoIterator<Item = [u8; N]>,
    ) -> usize {
        let start = bytes.len();
        native_row!(mut bytes; pointer => (start - pointer) as u32, pointer + 4 => 2u32);
        bytes.extend(content.into_iter().flatten());
        start
    }

    #[test]
    fn skeleton_keeps_group_ids_and_rejects_cycles_aliases_and_truncation() -> Result<()> {
        let mut bytes = vec![0; 96];
        table(&mut bytes, 24, [70000u32, 90000].map(u32::to_le_bytes));
        table(&mut bytes, 32, [u32::MAX, 70000].map(u32::to_le_bytes));
        let hierarchy = table(
            &mut bytes,
            40,
            [0x110i16, 0, -1, 0, 0x110, 1, 0, 1].map(i16::to_le_bytes),
        );
        let names = table(&mut bytes, 48, [[0; 8]]);
        for (i, name) in [b"root\0".as_slice(), b"child\0"].into_iter().enumerate() {
            let pointer = names + i * 4;
            let start = bytes.len();
            bytes.extend(name);
            native_row!(mut bytes; pointer => (start - pointer) as u32);
        }
        let global = [
            glam::Mat4::from_translation(glam::Vec3::new(10., 0., 0.)),
            glam::Mat4::from_translation(glam::Vec3::new(20., 0., 0.)),
        ];
        let matrices = |values: [glam::Mat4; 2]| {
            values
                .into_iter()
                .flat_map(|m| m.to_cols_array().map(f32::to_le_bytes))
        };
        table(&mut bytes, 64, matrices(global));
        table(&mut bytes, 72, matrices(global.map(|m| m.inverse())));
        let visibility_parents = table(&mut bytes, 80, [-1i16, 0].map(i16::to_le_bytes));
        let constraints = table(&mut bytes, 88, [[0x13, 0, 1, 0], [0; 4]]);
        let rest = Transform {
            translation: [10., 0., 0.],
            ..Default::default()
        };
        let pose = bindings::Pose {
            channels: vec![(0x80001, 70000), (0x80001, 90000)],
            rest: [(70000, rest), (90000, rest)].into(),
            visible: [(70000, (0, false)), (90000, (1, true))].into(),
        };
        let parse = |bytes: &[u8]| read(&Reader(bytes), 0, &pose);
        let nodes = parse(&bytes)?;
        observe!("native skeleton";
            map_rows(&nodes, |node| node.binding) => [70000,90000];
            nodes[1].rest.translation[0] => 10.;
            nodes[1].name => "child";
            nodes[1].parent => Some(0);
            !nodes[0].visible && nodes[1].visible;
            !nodes[0].camera_facing && nodes[1].camera_facing;
        );
        crate::tests::rejects_native!(bytes, parse, [bytes.len()-1];
            constraints + 2 => 2u16, hierarchy + 4 => 1u16,
            100 => 70000u32, visibility_parents + 2 => -1i16,
            12 => 1u16, 28 => u32::MAX,
        );
        let mut missing = pose.clone();
        let removed = missing.rest.remove(&90000).unwrap();
        missing.rest.insert(90001, removed);
        assert!(read(&Reader(&bytes), 0, &missing).is_err());
        let mut missing = pose.clone();
        missing.visible.remove(&90000);
        assert!(read(&Reader(&bytes), 0, &missing).is_err());
        Ok(())
    }
}
