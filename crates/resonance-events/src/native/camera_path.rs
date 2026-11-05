use super::{NativeHost, require};
use crate::camera::CameraRig;
use symphonia_constants::CameraPathCommand;
use symphonia_script::vm::NativeValue;
impl NativeHost<'_> {
    pub(super) fn camera_path(&mut self, a: &[i32]) -> Result<(), String> {
        let rig = self
            .world
            .field_camera
            .get_or_insert_with(CameraRig::default);
        let path = rig.path_parameters();
        let xyz = [a[1] as f32, a[2] as f32, a[3] as f32];
        match CameraPathCommand::try_from(a[0]) {
            Ok(CameraPathCommand::SetMode) => {
                require((0..=1).contains(&a[1]), "invalid camera path mode")?;
                path.mode = a[1] as u8;
            }
            Ok(CameraPathCommand::GetMode) => {
                self.registers[0] = NativeValue::Scalar(i32::from(path.mode))
            }
            Ok(CameraPathCommand::ToggleMode) => {
                self.registers[0] = NativeValue::Scalar(i32::from(path.toggle_mode()))
            }
            Ok(CameraPathCommand::MovePosition) => path.position.request(xyz, a[4])?,
            Ok(CameraPathCommand::ReadPosition) => self.registers[..3]
                .clone_from_slice(&path.position.value.map(|v| NativeValue::Scalar(v as i32))),
            Ok(CameraPathCommand::ChangeFov) => {
                require((100..17900).contains(&a[1]), "invalid path FOV")?;
                path.fov.request(a[1] as f32 / 100., a[2])?;
            }
            Ok(CameraPathCommand::ReadFov) => {
                self.registers[0] = NativeValue::Scalar((path.fov.value * 100.) as i32)
            }
            Ok(CameraPathCommand::SetActor) => {
                path.actor = if a[1] == crate::CONTROLLED_ACTOR {
                    self.world.controlled_actor
                } else {
                    a[1]
                }
            }
            Ok(CameraPathCommand::ReadActor) => self.registers[0] = NativeValue::Scalar(path.actor),
            Ok(CameraPathCommand::MoveOffset) => path.offset.request(xyz, a[4])?,
            Ok(CameraPathCommand::ReadOffset) => self.registers[..3]
                .clone_from_slice(&path.offset.value.map(|v| NativeValue::Scalar(v as i32))),
            // Preserve signed endpoints: a pan from 15 to -15 crosses zero.
            Ok(CameraPathCommand::Rotate) => path.angles.request(xyz.map(|v| v % 360.), a[4])?,
            Ok(CameraPathCommand::ReadAngles) => self.registers[..3]
                .clone_from_slice(&path.angles.value.map(|v| NativeValue::Scalar(v as i32))),
            Ok(CameraPathCommand::ReadAnglesToActor) => {
                let actor = if a[1] == crate::CONTROLLED_ACTOR {
                    self.world.controlled_actor
                } else {
                    a[1]
                };
                let actor = self
                    .world
                    .actors
                    .get(&actor)
                    .ok_or("camera aim actor is missing")?;
                let [x, y, z] = std::array::from_fn(|i| {
                    actor.position[i] + a[i + 2] as f32 - path.position.value[i] as f32
                });
                self.registers[..3].clone_from_slice(
                    &[
                        x.hypot(y).atan2(-z).to_degrees() as i32,
                        0,
                        (-x).atan2(y).to_degrees().rem_euclid(360.) as i32,
                    ]
                    .map(NativeValue::Scalar),
                );
            }
            _ => return Err(format!("camera path command {} is not implemented", a[0])),
        }
        Ok(())
    }
}
