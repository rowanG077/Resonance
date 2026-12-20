//! Preview dynamics reuse the field solver and share the resulting outline pose.
use super::*;
use crate::secondary_motion::Rig;
use crate::sparse_animation::affine::Poses;

#[allow(clippy::type_complexity)] // Snapshot authored world poses before writing local bones.
pub(super) fn apply(
    state: Option<Res<crate::new_game::Session>>,
    viewer: Res<Viewer>,
    mut rigs: Query<&mut Rig>,
    mut transforms: Poses,
) {
    let Some(menu) = state.as_deref().and_then(|s| s.menu()) else {
        return;
    };
    let Some(preview) = menu.preview() else {
        return;
    };
    let Some(primary) = viewer.parts().first() else {
        return;
    };
    let Some(root) = primary.root() else { return };
    let Ok(mut rig) = rigs.get_mut(root) else {
        return;
    };
    let roots = primary.art.pose_chains(primary.clip);
    let helper = transforms.actors.p0();
    let Some(()) = rig.advance(
        &helper,
        &default(),
        Quat::from_rotation_z(preview.yaw.to_radians()),
        None,
        menu.tick,
        true,
        roots,
    ) else {
        return;
    };
    let pose = &rigs.get(root).unwrap().pose;
    for root in viewer.roots() {
        if let Ok(rig) = rigs.get(root) {
            rig.stage(&helper, pose, true, &mut transforms.work);
        }
    }
    transforms.flush();
}
