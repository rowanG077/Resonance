//! Cooked, vector-derived Kenney CC0 input prompts (256px per glyph).
use anyhow::Context as ContextExt;
use bevy::prelude::*;
#[cfg(test)]
use resonance_content::input::AxisDirection;
use resonance_content::input::{Keymap, PhysicalInput, StandardAction};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PromptDevice {
    Keyboard,
    #[default]
    Controller,
}
pub(crate) use resonance_content::input_prompts::Atlas;
#[cfg(test)]
pub(crate) use resonance_content::input_prompts::fixture::{default_atlas, test_image};
pub(crate) fn install(app: &mut App) {
    app.init_resource::<DeviceTracker>();
}
#[derive(Clone, Debug)]
pub(crate) struct Prepared {
    pub atlas: std::sync::Arc<Atlas>,
    pub image: Handle<Image>,
}
pub(crate) fn prepare(
    read: &impl Fn(&str) -> anyhow::Result<Vec<u8>>,
    server: &AssetServer,
) -> anyhow::Result<Prepared> {
    use resonance_content::input_prompts as prompts;
    let atlas: Atlas = serde_json::from_slice(
        &read(prompts::MANIFEST_PATH).with_context(|| prompts::MANIFEST_PATH)?,
    )
    .with_context(|| prompts::MANIFEST_PATH)?;
    atlas.validate()?;
    let image = server
        .load_builder()
        .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
            settings.sampler = bevy::image::ImageSampler::linear();
        })
        .load(prompts::IMAGE_PATH);
    Ok(Prepared {
        atlas: std::sync::Arc::new(atlas),
        image,
    })
}

#[derive(Resource, Default)]
pub(crate) struct DeviceTracker {
    device: PromptDevice,
    axes: BTreeMap<Entity, [StickActivity; 4]>,
}
#[derive(Clone, Copy, Default)]
struct StickActivity {
    anchor: f32,
    direction: i8,
}
impl StickActivity {
    fn sample(&mut self, value: f32) -> bool {
        // Prompt switching needs a wider neutral band than movement itself.
        // A moderate walking tilt still counts, but noise around the gameplay
        // dead zone (0.2) must not repeatedly activate the controller.
        const ACTIVATE: f32 = 0.3;
        const RELEASE: f32 = 0.15;
        const MOTION: f32 = 0.1;
        if value.abs() <= RELEASE {
            *self = Self::default();
            return false;
        }
        let direction = if value < 0. { -1 } else { 1 };
        if value.abs() > ACTIVATE && direction != self.direction {
            self.anchor = value;
            self.direction = direction;
            return true;
        }
        if direction != self.direction {
            return false;
        }
        let outward = value.abs() - self.anchor.abs() >= MOTION;
        // Accumulate slow movement; inward movement only updates the anchor.
        if (value - self.anchor).abs() >= MOTION {
            self.anchor = value;
        }
        value.abs() > ACTIVATE && outward
    }
}
impl DeviceTracker {
    pub(crate) fn device(&self) -> PromptDevice {
        self.device
    }
    fn sample<'a, 'b, I: Iterator<Item = &'b PhysicalInput>>(
        &mut self,
        keys: &ButtonInput<KeyCode>,
        pads: impl IntoIterator<Item = (Entity, &'a Gamepad)>,
        configured: impl Fn() -> I,
        keymap: &Keymap,
    ) {
        let configured_press = |input: &PhysicalInput| {
            configured().any(|bound| {
                bound == input || bound.shared_direction() && keymap.same_arte_input(bound, input)
            })
        };
        let overlay = keys.pressed(KeyCode::Tab)
            && (keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight));
        let keyboard = keys.get_just_pressed().any(|key| {
            !(overlay && matches!(key, KeyCode::Tab | KeyCode::ShiftLeft | KeyCode::ShiftRight))
                && configured_press(&PhysicalInput::Key(format!("{key:?}")))
        });
        let mut controller = false;
        let mut connected = BTreeSet::new();
        for (entity, pad) in pads {
            connected.insert(entity);
            controller |= pad
                .get_just_pressed()
                .any(|button| configured_press(&PhysicalInput::Button(format!("{button:?}"))));
            let samples = crate::input::stick_axes(pad, std::convert::identity);
            let axes = self.axes.entry(entity).or_default();
            for (axis, (direction, value)) in axes.iter_mut().zip(samples) {
                controller |=
                    axis.sample(value) && configured_press(&PhysicalInput::Axis(direction));
            }
        }
        self.axes.retain(|entity, _| connected.contains(entity));
        // Bevy's keyboard and gamepad batches have no shared event timestamp.
        // An ambiguous frame retains the current device instead of giving
        // either device unconditional priority.
        if keyboard != controller {
            self.device = if keyboard {
                PromptDevice::Keyboard
            } else {
                PromptDevice::Controller
            };
        }
    }
}
/// Validate each recorded chord once. Direction and button edges can then
/// scan the two borrowed binding slices without allocating per event.
fn chord_inputs<'a>(
    map: &Keymap,
    chords: impl IntoIterator<Item = &'a resonance_content::input::InputChord>,
) -> Vec<&'a PhysicalInput> {
    chords
        .into_iter()
        .filter(|chord| chord.validate(map).is_ok())
        .flat_map(|chord| &chord.0)
        .collect()
}

pub(crate) fn track_device(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<(Entity, &Gamepad)>,
    sources: crate::input::BindingSources,
    mut tracker: ResMut<DeviceTracker>,
) {
    let (map, party) = sources.active();
    let chords = party.into_iter().flat_map(|party| {
        party.members.iter().flat_map(move |owner| {
            owner
                .recorded_bindings()
                .filter(move |binding| party.active_binding_caster(owner, binding).is_some())
                .map(|binding| &binding.chord)
        })
    });
    // Most frames have no fresh input. Resolve and validate the party's
    // recorded chords on the first relevant press or stick edge only.
    let extra = std::cell::LazyCell::new(|| chord_inputs(map, chords));
    let configured = || map.bindings.iter().flatten().chain(extra.iter().copied());
    tracker.sample(&keys, pads.iter(), configured, map);
}
pub(crate) fn action_input(
    map: &Keymap,
    action: StandardAction,
    device: PromptDevice,
) -> Option<&PhysicalInput> {
    map.get(action)
        .iter()
        .find(|i| i.keyboard() == (device == PromptDevice::Keyboard))
        .or_else(|| map.get(action).first())
}
pub(crate) fn action_rect_state(
    atlas: &Atlas,
    map: &Keymap,
    action: StandardAction,
    pressed: bool,
    device: PromptDevice,
) -> [u32; 4] {
    icon(atlas, action_input(map, action, device), pressed).0
}
pub(crate) fn named_state(atlas: &Atlas, name: &str, pressed: bool) -> [u32; 4] {
    if pressed && let Some(rect) = atlas.pressed.get(name) {
        return *rect;
    }
    atlas
        .icons
        .get(name)
        .copied()
        .unwrap_or(atlas.icons["button"])
}
#[cfg(test)]
pub(crate) fn rect(atlas: &Atlas, input: &PhysicalInput) -> [u32; 4] {
    rect_state(atlas, input, false)
}
#[cfg(test)]
fn rect_state(atlas: &Atlas, input: &PhysicalInput, pressed: bool) -> [u32; 4] {
    icon(atlas, Some(input), pressed).0
}
/// An unbound action has a plain cap. An unknown binding adds its label.
pub(crate) fn icon(
    atlas: &Atlas,
    input: Option<&PhysicalInput>,
    pressed: bool,
) -> ([u32; 4], Option<String>) {
    let key = input.and_then(|i| icon_name(atlas, i));
    let rect = named_state(atlas, key.as_deref().unwrap_or("button"), pressed);
    (rect, input.filter(|_| key.is_none()).map(short_label))
}
fn short_label(input: &PhysicalInput) -> String {
    match input {
        PhysicalInput::Button(button) => button
            .strip_prefix("Other(")
            .and_then(|n| n.strip_suffix(')'))
            .map(|n| format!("B{n}"))
            .unwrap_or_else(|| button.clone()),
        _ => input.label(),
    }
}
pub(crate) fn name(input: &PhysicalInput) -> String {
    match input {
        PhysicalInput::Action(action) => {
            use resonance_content::input::ArteAction::*;
            match action {
                Tech => "pad_b",
                MoveUp => "stick_l_up",
                MoveDown => "stick_l_down",
                MoveHorizontal => "stick_l_horizontal",
                CameraUp => "stick_r_up",
                CameraDown => "stick_r_down",
            }
            .into()
        }
        PhysicalInput::Direction(direction) => {
            use resonance_content::input::{DirectionSlot::*, DirectionSource::*};
            let prefix = match direction.source {
                Keyboard => "key",
                DPad => "pad_dpad",
                LeftStick => "stick_l",
                RightStick => "stick_r",
            };
            let suffix = match direction.slot {
                Horizontal => "horizontal",
                Left => "left",
                Right => "right",
                Up => "up",
                Down => "down",
            };
            format!("{prefix}_{suffix}")
        }
        PhysicalInput::Key(key) => {
            let name = match key.as_str() {
                "ArrowLeft" => "left",
                "ArrowRight" => "right",
                "ArrowUp" => "up",
                "ArrowDown" => "down",
                "PageUp" => "page_up",
                "PageDown" => "page_down",
                "ShiftLeft" | "ShiftRight" => "shift",
                "ControlLeft" | "ControlRight" => "control",
                "AltLeft" | "AltRight" => "alt",
                "BracketLeft" => "bracket_left",
                "BracketRight" => "bracket_right",
                "SuperLeft" | "SuperRight" => "win",
                "Fn" => "function",
                "NumpadAdd" => "plus",
                "NumpadSubtract" => "minus",
                "NumpadMultiply" => "asterisk",
                "NumpadDivide" => "slash",
                "NumpadDecimal" => "period",
                other => ["Key", "Digit", "Numpad"]
                    .iter()
                    .find_map(|prefix| other.strip_prefix(prefix))
                    .unwrap_or(other),
            };
            format!("key_{}", name.to_lowercase())
        }
        PhysicalInput::Button(button) => match button.as_str() {
            "South" => "pad_a",
            "East" => "pad_b",
            "West" => "pad_x",
            "North" => "pad_y",
            // Extra C/Z buttons use the same labeled blue/gold generic caps;
            // they must not fall back to an unlabeled or native controller picture.
            "C" => "key_c",
            "Z" => "key_z",
            "DPadLeft" => "pad_dpad_left",
            "DPadRight" => "pad_dpad_right",
            "DPadUp" => "pad_dpad_up",
            "DPadDown" => "pad_dpad_down",
            "LeftTrigger" => "pad_l1",
            "RightTrigger" => "pad_r1",
            "LeftTrigger2" => "pad_l2",
            "RightTrigger2" => "pad_r2",
            "LeftThumb" => "pad_l3",
            "RightThumb" => "pad_r3",
            "Start" => "pad_start",
            "Select" => "pad_back",
            _ => "button",
        }
        .into(),
        PhysicalInput::Axis(axis) => name(&PhysicalInput::Direction(axis.direction())),
    }
}
fn icon_name(atlas: &Atlas, input: &PhysicalInput) -> Option<String> {
    let name = name(input);
    (atlas.icons.contains_key(&name)
        && !matches!(input, PhysicalInput::Button(_) if name=="button"))
    .then_some(name)
}
#[cfg(test)]
fn has_specific_icon(atlas: &Atlas, input: &PhysicalInput) -> bool {
    icon_name(atlas, input).is_some()
}

pub(crate) struct PromptQuad {
    pub rect: [f32; 4],
    pub uv: [u32; 4],
    pub label: Option<String>,
    pub pressed: bool,
}
impl PromptQuad {
    pub fn key(atlas: &Atlas, input: &PhysicalInput, rect: [f32; 4], pressed: bool) -> Self {
        let (uv, label) = icon(atlas, Some(input), pressed);
        Self {
            rect,
            pressed,
            uv,
            label,
        }
    }

    /// Generic caps put a short label above the centre of the key.
    pub fn caption(&self, size: f32) -> Option<(&str, [f32; 2], [f32; 2])> {
        let label = self.label.as_deref()?;
        let width = (size / label.len().max(1) as f32).min(12.);
        let [x, y, ..] = self.rect;
        Some((label, [x + 3., y + size * 0.3], [width, size * 0.4]))
    }
}
/// Resolve script glyphs at draw time, including remaps and the active device.
/// A keyboard direction group consists of individual configured keys, never a
/// baked controller picture or a grouped-arrow key graphic.
pub(crate) fn controller_quads(
    atlas: &Atlas,
    map: &Keymap,
    id: usize,
    [left, top, right, bottom]: [f32; 4],
    pressed_frame: bool,
    device: PromptDevice,
) -> anyhow::Result<Vec<PromptQuad>> {
    use resonance_content::input_prompts::ControllerGlyph as G;
    let glyph = resonance_content::input_prompts::controller_glyph(id)
        .ok_or_else(|| anyhow::anyhow!("unknown controller glyph {id}"))?;
    let rect = [left, top, right, bottom];
    use StandardAction::*;
    let actions: &[StandardAction] = match glyph {
        G::Movement => &[MoveUp, MoveLeft, MoveDown, MoveRight],
        G::Camera => &[CameraUp, CameraLeft, CameraDown, CameraRight],
        G::Orders => &[OrderUp, OrderLeft, OrderCancel, OrderRight],
        G::Horizontal => &[MoveLeft, MoveRight],
        G::Panel => anyhow::bail!("window ornament is not an input prompt"),
        G::Action(action, pressed) => {
            return Ok(action_input(map, action, device)
                .map(|input| PromptQuad::key(atlas, input, rect, pressed && pressed_frame))
                .into_iter()
                .collect());
        }
    };
    let horizontal = glyph == G::Horizontal;
    let inputs = actions
        .iter()
        .enumerate()
        .filter_map(|(i, &action)| action_input(map, action, device).map(|input| (i, input)));
    let mut group = inputs.clone().peekable();
    if group.peek().is_some() && group.all(|(_, input)| matches!(input, PhysicalInput::Axis(_))) {
        let pressed = horizontal && pressed_frame;
        let name = if horizontal {
            "stick_horizontal"
        } else {
            "stick"
        };
        return Ok(vec![PromptQuad {
            rect,
            uv: named_state(atlas, name, pressed),
            label: None,
            pressed,
        }]);
    }
    let columns = if horizontal { 2. } else { 3. };
    let size = ((right - left) / columns).min((bottom - top) / 2.);
    let x = left + ((right - left) - size * columns) / 2.;
    let y = top + ((bottom - top) - size * 2.) / 2.;
    Ok(inputs
        .map(|(index, input)| {
            let [dx, dy] = if horizontal {
                [index as f32, 0.5]
            } else {
                [[1., 0.], [0., 1.], [1., 1.], [2., 1.]][index]
            };
            let [x, y] = [x + dx * size, y + dy * size];
            PromptQuad::key(atlas, input, [x, y, x + size, y + size], false)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::observe;
    #[test]
    fn script_and_inline_glyphs_resolve_remapped_icons_and_pressed_frames() -> anyhow::Result<()> {
        use resonance_content::input_prompts::{ControllerGlyph, controller_glyph};
        let mut atlas = default_atlas().clone();
        let mut map = Keymap::default();
        // Deterministic keyboard prompts, independent of the active device.
        for row in &mut map.bindings {
            row.retain(PhysicalInput::keyboard);
        }
        let draw = |atlas: &Atlas, map: &Keymap, id, pressed| {
            controller_quads(
                atlas,
                map,
                id,
                [0., 0., 24., 24.],
                pressed,
                PromptDevice::Controller,
            )
        };
        for id in 0..39 {
            let glyph = controller_glyph(id).unwrap();
            if glyph == ControllerGlyph::Panel {
                continue;
            }
            let quads = draw(&atlas, &map, id, true)?;
            assert!(!quads.is_empty(), "missing glyph {id}");
            for quad in &quads {
                assert!(
                    quad.rect[0] >= 0.
                        && quad.rect[1] >= 0.
                        && quad.rect[2] <= 24.
                        && quad.rect[3] <= 24.
                );
            }
            if let ControllerGlyph::Action(action, pressed) = glyph {
                let input = &map.get(action)[0];
                observe!(
                    quads.len() => 1,
                    quads[0].uv => rect_state(&atlas, input, pressed),
                    draw(&atlas, &map, id, false)?[0].uv => rect_state(&atlas, input, false),
                );
            }
        }
        for (id, action) in [
            (28, StandardAction::OrderUp),
            (29, StandardAction::OrderCancel),
            (30, StandardAction::OrderRight),
            (31, StandardAction::OrderLeft),
        ] {
            assert_eq!(
                controller_glyph(id),
                Some(ControllerGlyph::Action(action, false))
            );
        }
        let key = PhysicalInput::Key("F11".into());
        map.assign(StandardAction::Confirm, key.clone());
        atlas.icons.insert("key_f11".into(), [12, 24, 256, 256]);
        atlas.pressed.insert("key_f11".into(), [300, 24, 256, 256]);
        for (id, x) in [(5, 12), (6, 300)] {
            assert_eq!(
                draw(&atlas, &map, id, true)?[0].uv,
                [x, 24, 256, 256],
                "glyph {id}"
            );
        }
        assert!(draw(&atlas, &map, 39, true).is_err());
        Ok(())
    }
    #[test]
    fn cooked_atlas_covers_defaults_at_high_resolution() {
        let atlas = default_atlas();
        let map = Keymap::default();
        for input in map.bindings.iter().flatten() {
            assert!(
                atlas.icons.contains_key(&name(input)),
                "missing icon: {input:?}"
            );
            assert!(
                has_specific_icon(atlas, input),
                "unlabeled default input: {input:?}"
            );
            assert_eq!(rect(atlas, input)[2..], [256, 256]);
        }
        assert_eq!(&test_image()[..12], b"\xabKTX 20\xbb\r\n\x1a\n");
    }

    #[test]
    fn physical_buttons_use_canonical_labels_without_atlas_aliases() {
        for (button, icon) in [
            ("South", "pad_a"),
            ("East", "pad_b"),
            ("West", "pad_x"),
            ("North", "pad_y"),
            ("C", "key_c"),
            ("Z", "key_z"),
            ("LeftTrigger", "pad_l1"),
            ("RightTrigger", "pad_r1"),
            ("LeftTrigger2", "pad_l2"),
            ("RightTrigger2", "pad_r2"),
            ("LeftThumb", "pad_l3"),
            ("RightThumb", "pad_r3"),
            ("Start", "pad_start"),
            ("Select", "pad_back"),
        ] {
            let input = PhysicalInput::Button(button.into());
            observe!(name(&input) => icon, has_specific_icon(default_atlas(), &input));
        }
        let unknown = PhysicalInput::Button("Other(42)".into());
        observe!(!has_specific_icon(default_atlas(), &unknown), short_label(&unknown) => "B42");
    }
}

#[cfg(test)]
mod loading_tests {
    use super::*;
    use crate::test_support::TestApp;
    use resonance_content::input_prompts as prompts;

    fn image_app(root: &std::path::Path) -> App {
        let mut app = App::new();
        crate::texture::decoded_files(&mut app, root);
        crate::field_ui::fixture::images(&mut app, root)
            .register_asset_loader(bevy::image::ImageLoader::new(
                bevy::image::CompressedImageFormats::NONE,
            ))
            .add_plugins(crate::texture::TexturePlugin);
        app.finish();
        app.cleanup();
        app
    }

    resonance_content::scenarios! {
        setup { let app = image_app(std::path::Path::new("assets")); }
        missing_manifest_reports_the_path {
            let error = prepare(
                &|_| anyhow::bail!("absent"),
                app.read_resource::<AssetServer>(),
            )
            .unwrap_err();
            assert!(format!("{error:#}").contains(prompts::MANIFEST_PATH));
        }

        cooked_manifest_changes_prompt_rectangles {
            let server = app.read_resource::<AssetServer>();
            let mut modified = default_atlas().clone();
            modified.icons.insert("key_z".into(), [0, 0, 512, 512]);
            let loaded = prepare(
                &|path| match path {
                    prompts::MANIFEST_PATH => Ok(serde_json::to_vec(&modified)?),
                    _ => anyhow::bail!("presentation preparation must only read the layout"),
                },
                server,
            )?;
            assert_eq!(
                server.get_path(loaded.image.id()).unwrap().to_string(),
                prompts::IMAGE_PATH
            );
            let z = PhysicalInput::Key("KeyZ".into());
            assert_ne!(rect(default_atlas(), &z), rect(&loaded.atlas, &z));
            assert_eq!(rect(&loaded.atlas, &z), [0, 0, 512, 512]);
        }
    }

    #[test]
    fn the_normal_image_loader_decodes_textures_and_reports_missing_or_corrupt_files()
    -> anyhow::Result<()> {
        let [width, height] = default_atlas().size;
        let compressed = resonance_formats::gpu::encode_rgba8(
            width,
            height,
            &[17, 31, 59, 255].repeat((width * height) as usize),
        )?;
        use bevy::render::render_resource::TextureFormat::{Rgba8Unorm, Rgba8UnormSrgb};
        let srgb = resonance_formats::ktx2::with_transfer(compressed.clone(), true)?;
        for (bytes, format) in [
            (Some(test_image()), Some(Rgba8Unorm)),
            (Some(compressed.as_slice()), Some(Rgba8Unorm)),
            (Some(srgb.as_slice()), Some(Rgba8UnormSrgb)),
            (Some(b"invalid KTX2".as_slice()), None),
            (None, None),
        ] {
            let root = crate::test_support::Overlay::empty()?;
            if let Some(bytes) = bytes {
                root.write(prompts::IMAGE_PATH, bytes)?;
            }
            root.save(prompts::MANIFEST_PATH, default_atlas())?;
            let mut app = image_app(&root.path());
            // Preparation reads only the layout. The image loader owns the
            // texture read, decoding and any texture errors.
            let prepared = prepare(
                &|path| Ok(std::fs::read(root.path().join(path))?),
                app.read_resource::<AssetServer>(),
            )?;
            let loaded = crate::test_support::until(5, 5, "image loader did not finish", || {
                app.update();
                if let Some(image) = app.read_resource::<Assets<Image>>().get(&prepared.image) {
                    assert_eq!([image.width(), image.height()], prepared.atlas.size);
                    return Ok(Some(Some(image.texture_descriptor.format)));
                }
                let state = app
                    .read_resource::<AssetServer>()
                    .get_load_state(prepared.image.id());
                Ok(matches!(state, Some(bevy::asset::LoadState::Failed(_))).then_some(None))
            })?;
            assert_eq!(loaded, format);
        }
        Ok(())
    }
}

#[cfg(test)]
mod device_tests {
    use super::*;
    use crate::input::fixture::{Change, Devices};
    use crate::test_support::TestApp;
    use Change::{Button, Press, Tilt};
    use GamepadAxis::LeftStickX;
    use GamepadButton::{East, South};
    use KeyCode::{Enter, F11, F24, KeyA};
    use PromptDevice::{Controller, Keyboard};
    use StandardAction::Confirm;
    use resonance_content::input::fixture::{chord, key, pad};
    use resonance_content::observe;

    #[derive(Default)]
    struct Trace {
        state: Devices,
        tracker: DeviceTracker,
        map: Keymap,
        configured: Option<Vec<PhysicalInput>>,
        unplugged: bool,
    }
    impl Trace {
        fn frame<const N: usize>(&mut self, events: [Change; N], expected: PromptDevice) {
            // Prompt rows represent fresh keyboard presses, including repeats
            // separated by a release. Buttons and sticks stay held across rows.
            for change in events {
                if let Press(code) = change {
                    self.state.keys.release(code);
                }
            }
            self.state.sample(events);
            let pads = (!self.unplugged).then_some((Entity::from_bits(1), &self.state.pad));
            let controls = self
                .configured
                .as_ref()
                .map(std::slice::from_ref)
                .unwrap_or(&self.map.bindings);
            self.tracker.sample(
                &self.state.keys,
                pads,
                || controls.iter().flatten(),
                &self.map,
            );
            assert_eq!(self.tracker.device(), expected, "events {events:?}");
        }
        fn tilts(&mut self, axis: GamepadAxis, values: &[f32], expected: PromptDevice) {
            for &v in values {
                self.frame([Tilt(axis, v)], expected);
            }
        }
    }

    #[test]
    fn shared_digital_slots_activate_prompts_for_either_horizontal_direction() {
        use resonance_content::input::{ArteDirection, DirectionSlot, DirectionSource};
        let mut map = Keymap::default();
        map.assign(StandardAction::MoveLeft, key("KeyJ"));
        map.assign(StandardAction::MoveRight, key("KeyL"));
        for (source, from, to, events) in [
            (
                DirectionSource::Keyboard,
                Controller,
                Keyboard,
                [KeyCode::KeyJ, KeyCode::KeyL].map(Press),
            ),
            (
                DirectionSource::DPad,
                Keyboard,
                Controller,
                [GamepadButton::DPadLeft, GamepadButton::DPadRight].map(Button),
            ),
        ] {
            let dir = ArteDirection {
                source,
                slot: DirectionSlot::Horizontal,
            };
            let input = PhysicalInput::Direction(dir);
            assert!(has_specific_icon(default_atlas(), &input));
            for event in events {
                let mut trace = Trace {
                    map: map.clone(),
                    configured: Some(vec![input.clone()]),
                    ..default()
                };
                trace.tracker.device = from;
                trace.frame([event], to);
            }
        }
    }

    #[test]
    fn separate_apps_keep_independent_prompt_devices_and_rendered_icons() {
        let make_app = || {
            let mut app = App::new();
            app.init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<DeviceTracker>()
                .add_systems(Update, track_device);
            app
        };
        let mut keys = make_app();
        let mut pad = make_app();
        keys.edit_resource::<ButtonInput<KeyCode>>().press(Enter);
        keys.update();
        let mut gamepad = Gamepad::default();
        gamepad.digital_mut().press(South);
        pad.world_mut().spawn(gamepad);
        pad.update();

        let map = Keymap::default();
        let device = |app: &App| app.read_resource::<DeviceTracker>().device();
        let (keyboard, controller) = (device(&keys), device(&pad));
        let input = |d| action_input(&map, Confirm, d);
        let quad = |d| action_rect_state(default_atlas(), &map, Confirm, false, d);
        observe!("independent prompt sources";
            (keyboard,controller) => (Keyboard,Controller);
            input(keyboard) => Some(&key("Enter"));
            input(controller) => Some(&PhysicalInput::Button("South".into()));
            quad(keyboard) != quad(controller);
        );
        keys.edit_resource::<ButtonInput<KeyCode>>().clear();
        keys.update();
        assert_eq!(device(&pad), controller);
    }

    #[test]
    fn only_configured_presses_switch_device_and_holding_does_not_reclaim_it() {
        let mut trace = Trace::default();
        assert_eq!(trace.tracker.device(), Controller);
        trace.frame([Press(F24)], Controller);
        trace.frame([Press(Enter)], Keyboard);
        trace.frame([Button(GamepadButton::Other(27))], Keyboard);
        trace.frame([Button(South)], Controller);
        trace.frame([Press(F24)], Controller);
        trace.frame([Press(Enter)], Keyboard); // South is held
        trace.frame([], Keyboard);
    }

    #[test]
    fn remaps_and_valid_arte_assignment_components_define_eligible_inputs() {
        let mut map = Keymap::default();
        map.assign(Confirm, key("KeyJ"));
        let valid = chord([key("F11"), key("KeyJ")]);
        let invalid = chord([key("F12"), key("F12")]);
        let extra = chord_inputs(&map, [&valid, &invalid]);
        let configured: Vec<_> = map
            .bindings
            .iter()
            .flatten()
            .chain(extra)
            .cloned()
            .collect();
        for (name, expected) in [
            ("Enter", false),
            ("Space", false),
            ("F11", true),
            ("F12", false),
        ] {
            assert_eq!(configured.contains(&key(name)), expected, "{name}");
        }
        // Navigation uses the fixed controls while the editor is visible.
        let mut trace = Trace {
            configured: Some(configured),
            unplugged: true,
            ..default()
        };
        trace.frame([Press(Enter)], Controller);
        trace.frame([Press(F11)], Keyboard);
    }

    #[test]
    fn moderate_configured_stick_motion_counts_but_holding_noise_and_return_do_not() {
        let mut trace = Trace::default();
        trace.frame([Press(Enter)], Keyboard);
        trace.frame([Tilt(LeftStickX, 0.35)], Controller);
        trace.frame([Press(KeyA)], Keyboard);
        trace.tilts(LeftStickX, &[0.35, 0.37, 0.34, 0.22, 0.1, 0.], Keyboard);
        trace.frame([Tilt(LeftStickX, 0.35)], Controller);
        trace.unplugged = true;
        trace.frame([], Controller);
        assert!(
            trace.tracker.axes.is_empty(),
            "disconnected devices leave no stale anchors"
        );
    }

    #[test]
    fn only_the_configured_axis_direction_counts_and_slow_movement_accumulates() {
        let left = PhysicalInput::Axis(AxisDirection::LeftLeft);
        let mut trace = Trace {
            configured: Some(vec![key("Enter"), left]),
            ..default()
        };
        trace.frame([Press(Enter), Tilt(LeftStickX, 0.8)], Keyboard);
        trace.frame([Tilt(LeftStickX, -0.35)], Controller);
        trace.frame([Press(Enter)], Keyboard);
        trace.tilts(LeftStickX, &[-0.37, -0.40, -0.43], Keyboard);
        trace.frame([Tilt(LeftStickX, -0.47)], Controller);
    }

    #[test]
    fn platform_overlay_shortcut_does_not_switch_the_prompt_device() {
        let mut trace = Trace {
            unplugged: true,
            ..default()
        };
        trace.frame([Press(KeyCode::ShiftLeft), Press(KeyCode::Tab)], Controller);
    }

    #[test]
    fn stick_dead_zone_chatter_does_not_switch_before_or_after_a_deliberate_tilt() {
        use GamepadAxis::*;
        for axis in [LeftStickX, LeftStickY, RightStickX, RightStickY] {
            for sign in [-1_f32, 1.] {
                let mut trace = Trace::default();
                let chatter = [0.19, 0.21, 0.18, 0.22, 0.29].map(|v| sign * v);
                let tilt = Tilt(axis, sign * 0.35);
                trace.frame([Press(Enter)], Keyboard);
                trace.tilts(axis, &chatter, Keyboard);
                trace.frame([tilt], Controller);
                trace.frame([Press(Enter)], Keyboard);
                trace.frame([Tilt(axis, sign * 0.21)], Keyboard);
                trace.tilts(axis, &chatter, Keyboard);
                trace.tilts(axis, &[sign * 0., sign * 0.21], Keyboard);
                trace.frame([tilt], Controller);
            }
        }
    }

    #[test]
    fn simultaneous_device_activity_preserves_the_current_device() {
        for initial in [Controller, Keyboard] {
            for event in [Button(South), Tilt(LeftStickX, 0.5)] {
                let mut trace = Trace::default();
                trace.tracker.device = initial;
                trace.frame([Press(Enter), event], initial);
                trace.frame([], initial); // holding cannot break the tie
                trace.frame([Press(KeyA)], Keyboard);
                trace.frame([Button(East)], Controller);
            }
        }
    }

    #[test]
    fn title_draft_and_fixed_editor_controls_drive_navigation_and_prompt_switching() {
        for (focus, code, accepted) in [
            (0, KeyCode::KeyJ, true),
            (0, Enter, false),
            (6, KeyCode::KeyJ, false),
            (6, Enter, true),
        ] {
            // Saved preferences still use Enter, the title draft remaps it.
            let mut menu = crate::input::fixture::customize_menu(default());
            menu.ui.set_instance("menu::customize_state::panel", focus);
            menu.prime_page().unwrap();
            menu.customize.draft.keymap.assign(Confirm, key("KeyJ"));
            let mut app = App::new();
            app.init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<DeviceTracker>()
                .init_resource::<crate::field_view::Controls>()
                .init_resource::<crate::config::Preferences>()
                .insert_resource(crate::saves::title::TitleMenu(menu))
                .add_systems(
                    Update,
                    (track_device, crate::field_view::gather_controls).chain(),
                );
            app.edit_resource::<ButtonInput<KeyCode>>().press(code);
            app.update();
            let device = app.read_resource::<DeviceTracker>().device;
            let input = app.edit_resource::<crate::field_view::Controls>().consume();
            observe!(format_args!("focus {focus}, key {code:?}");
                device==Keyboard => accepted;
                input.pressed(resonance_events::input::Button::Accept) => accepted;
            );
        }
    }

    #[test]
    fn one_icon_uses_the_preferred_device_with_a_fallback_for_single_device_actions() {
        let mut map = Keymap::default();
        let key = key("F11");
        let button = pad("RightTrigger2");
        map.assign(Confirm, key.clone());
        map.assign(Confirm, button.clone());
        assert_eq!(action_input(&map, Confirm, Keyboard), Some(&key));
        assert_eq!(action_input(&map, Confirm, Controller), Some(&button));
        map.bindings[Confirm as usize].retain(PhysicalInput::keyboard);
        assert_eq!(action_input(&map, Confirm, Controller), Some(&key));
        let south = pad("South");
        map.bindings[Confirm as usize] = vec![south.clone()];
        assert_eq!(action_input(&map, Confirm, Keyboard), Some(&south));
    }
}
