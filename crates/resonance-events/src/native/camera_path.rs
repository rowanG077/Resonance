use super::{NativeHost, require};
use symphonia_constants::CameraPathCommand::{self, *};
use symphonia_script::vm::NativeValue;
impl NativeHost<'_> {
    pub(super) fn camera_path(&mut self, a: &[i32]) -> Result<(), String> {
        let actor = if a[1] == crate::CONTROLLED_ACTOR {
            self.world.controlled_actor
        } else {
            a[1]
        };
        let path = self
            .world
            .field_camera
            .get_or_insert_default()
            .path_parameters();
        let xyz = super::xyz(a, 1);
        let write_point = |point: [f64; 3]| point.map(|v| NativeValue::Scalar(v as i32));
        match CameraPathCommand::try_from(a[0]) {
            Ok(SetMode) => {
                require((0..=1).contains(&a[1]), "invalid camera path mode")?;
                path.mode = a[1] as u8;
            }
            Ok(GetMode) => self.registers[0] = NativeValue::Scalar(i32::from(path.mode)),
            Ok(ToggleMode) => {
                self.registers[0] = NativeValue::Scalar(i32::from(path.toggle_mode()))
            }
            Ok(MovePosition) => path.position.request(xyz, a[4])?,
            Ok(ReadPosition) => {
                self.registers[..3].clone_from_slice(&write_point(path.position.value))
            }
            Ok(ChangeFov) => {
                require((100..17900).contains(&a[1]), "invalid path FOV")?;
                path.fov.request(a[1] as f32 / 100., a[2])?;
            }
            Ok(ReadFov) => self.registers[0] = NativeValue::Scalar((path.fov.value * 100.) as i32),
            Ok(SetActor) => path.actor = actor,
            Ok(ReadActor) => self.registers[0] = NativeValue::Scalar(path.actor),
            Ok(MoveOffset) => path.offset.request(xyz, a[4])?,
            Ok(ReadOffset) => self.registers[..3].clone_from_slice(&write_point(path.offset.value)),
            // Preserve signed endpoints: a pan from 15 to -15 crosses zero.
            Ok(Rotate) => path.angles.request(xyz.map(|v| v % 360.), a[4])?,
            Ok(ReadAngles) => self.registers[..3].clone_from_slice(&write_point(path.angles.value)),
            Ok(ReadAnglesToActor) => {
                let actor = self
                    .world
                    .actors
                    .get(&actor)
                    .ok_or("camera aim actor is missing")?;
                let [x, y, z] = std::array::from_fn(|i| {
                    actor.position[i] + a[i + 2] as f32 - path.position.value[i] as f32
                });
                self.write_point([
                    x.hypot(y).atan2(-z).to_degrees() as i32,
                    0,
                    (-x).atan2(y).to_degrees().rem_euclid(360.) as i32,
                ]);
            }
            _ => return Err(format!("camera path command {} is not implemented", a[0])),
        }
        Ok(())
    }
}
