//! Field camera controls use the same orbit, bounds and easing as scenario events.
use super::*;
use symphonia_constants::WaitCondition;

// Keep read-only measurements and write-only bounds out of the editable properties.
const PROPERTY: Type = field_enum!(
    "game::camera::Property",
    CameraProperty,
    FovHundredths,
    PositionRate,
    TargetRate
);
const FLAG: Type = field_enum!(
    "game::camera::Flag",
    CameraProperty,
    Follow,
    AnchorToActor,
    AxisX,
    AxisY,
    AxisZ
);
const MEASUREMENT: Type = field_enum!(
    "game::camera::Measurement",
    CameraProperty,
    AngleX,
    AngleZ,
    Distance
);
const BOUND: Type = field_enum!(
    "game::camera::Bound",
    CameraProperty,
    PositionMinX,
    PositionMaxX,
    PositionMinY,
    PositionMaxY,
    PositionMinZ,
    PositionMaxZ,
    TargetMinX,
    TargetMaxX,
    TargetMinY,
    TargetMaxY,
    TargetMinZ,
    TargetMaxZ
);

field_api! {
    camera::get(property: PROPERTY) -> I32 => GetCameraProperty;
    camera::set(property: PROPERTY, value: I32) -> I32 => |h, a, m| {
        // The scenario setter truncates the previous FOV to whole degrees.
        let previous = h.scenario(NativeCall::GetCameraProperty, &a[..1], m)?;
        h.scenario(NativeCall::SetCameraProperty, a, m)?;
        Ok(previous)
    };
    camera::flag(flag: FLAG) -> Bool => GetCameraProperty;
    camera::set_flag(flag: FLAG, enabled: Bool) -> Bool => SetCameraProperty;
    camera::measure(measurement: MEASUREMENT) -> I32 => GetCameraProperty;
    camera::set_bound(bound: BOUND, value: I32) -> I32 => SetCameraProperty;
    camera::reset_bounds() => ResetCameraBounds;
    camera::set_target_actor(actor: ACTOR) => SetCameraTargetActor;
    camera::set_target_offset(x: I32, y: I32, z: I32) => SetCameraTargetOffset;
    camera::set_eye(relative: Bool, x: I32, y: I32, z: I32) => SetCameraEye;
    camera::set_orbit(pitch_degrees: I32, yaw_degrees: I32, distance: I32) => |h, a, m| {
        // Rotation around the orbit vector itself has no effect on the view.
        let y = h.world.field_camera.get_or_insert_default().current().angles[1] as i32;
        h.scenario(NativeCall::SetCameraOrbit, &[a[0].clone(), y.into(), a[1].clone(), a[2].clone()], m)
    };
    camera::set_fog(enabled: Bool, start: I32, end: I32, red: I32, green: I32, blue: I32) => |h, a, m| {
        for channel in &a[3..] {
            u8::try_from(channel.as_scalar()?).map_err(|_| "fog color outside 0..255")?;
        }
        h.scenario(NativeCall::ConfigureCameraFog, a, m)
    };
    // A zero hold keeps shaking until another shake command replaces it.
    camera::shake(amplitude: I32, decay: Type::Ticks, hold: Type::Ticks) => |h, a, m| {
        u16::try_from(a[1].as_scalar()?).map_err(|_| "camera shake decay exceeds 65535 ticks")?;
        h.scenario(NativeCall::ShakeCamera, a, m)
    };
    #[suspends]
    camera::wait() => |h, _, _| h.yield_command(WaitCondition::Camera, &NativeValue::Scalar(0));
}
