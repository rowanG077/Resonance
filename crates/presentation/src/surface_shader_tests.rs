//! Validate the renderer's actual shader graph without a device.
use bevy::shader::{ShaderCacheError, ShaderDefVal};

#[test]
fn native_frame_shaders_validate() -> anyhow::Result<()> {
    let (shaders, mut cache) = crate::FrameShaders::validation();
    let effects = [
        ("field_dissolve", &shaders.dissolve),
        ("field_flashback", &shaders.flashback),
        ("field_refraction", &shaders.refraction),
        ("native_scene_sample", &shaders.scene_sample),
    ];
    cache
        .get(0, shaders.fullscreen.id(), &[])
        .map_err(|error| anyhow::anyhow!("fullscreen vertex: {error:?}"))?;
    // Every pipeline of the native frame adds this, as `native::render::defs`.
    let native = |names: &[&'static str]| {
        let mut defs: Vec<ShaderDefVal> = names.iter().copied().map(ShaderDefVal::from).collect();
        defs.push(ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 1));
        defs
    };
    for interpolation in [
        &[][..],
        &["CLAMP_UI_ATLAS"][..],
        &["CLAMP_UI_ATLAS", "CENTROID_UI"][..],
        &["MULTISAMPLED_UI"][..],
    ] {
        for effect in [
            None,
            Some("RED_CHANNEL"),
            Some("GLYPH_PATTERN"),
            Some("SKIT_PORTRAIT"),
            Some("OPAQUE_IMAGE"),
        ] {
            let mut defs = native(interpolation);
            defs.extend(effect.map(ShaderDefVal::from));
            cache.get(0, shaders.ui.id(), &defs).map_err(|error| {
                anyhow::anyhow!("UI interpolation={interpolation:?}, effect={effect:?}: {error:?}")
            })?;
        }
    }
    for immediate in [false, true] {
        for (world, fog, skinned, layout) in [
            (false, false, false, false),
            (false, true, true, true),
            (false, false, false, true),
            (true, false, false, false),
            (true, true, false, false),
        ] {
            for material in [
                &[][..],
                &["CONSTANT_COLOR"][..],
                &["MULTIPLY_ALPHA_ONLY"][..],
                &["CLAMP_COLOR"][..],
                &["CLAMP_COLOR", "VERTEX_ALPHA"][..],
            ] {
                let mut defs = native(&[
                    "VERTEX_NORMALS",
                    "VERTEX_UVS_A",
                    "VERTEX_UVS_B",
                    "VERTEX_COLORS",
                ]);
                defs.extend(material.iter().copied().map(ShaderDefVal::from));
                for (name, enabled) in [
                    ("WORLD_SURFACE", world),
                    ("DISTANCE_FOG", fog),
                    ("SKINNED", skinned),
                    ("SURFACE_LAYOUT", layout),
                    ("NATIVE_IMMEDIATE_SLOT", immediate),
                ] {
                    if enabled {
                        defs.push(name.into());
                    }
                }
                for (stage, handle) in [
                    ("vertex", &shaders.surface_vertex),
                    ("fragment", &shaders.surface_fragment),
                ] {
                    cache.get(0, handle.id(), &defs).map_err(|error| {
                        anyhow::anyhow!(
                            "surface {stage}: immediate={immediate}, world={world}, fog={fog}, \
                             skinned={skinned}, layout={layout}, material={material:?}: {error:?}"
                        )
                    })?;
                }
            }
        }
    }
    // The flat quads: output, text, menu backdrop, model preview composite,
    // glow, water and blits, with and without vertex colors.
    for colors in [&[][..], &["VERTEX_COLORS"][..]] {
        cache
            .get(0, shaders.flat.id(), &native(colors))
            .map_err(|error| anyhow::anyhow!("flat quads {colors:?}: {error:?}"))?;
    }
    // Scene effects, single- and multisampled.
    for (name, handle) in &effects {
        for depth in [&[][..], &["MULTISAMPLED_DEPTH"][..]] {
            for masked in [false, true] {
                let mut defs: Vec<ShaderDefVal> =
                    depth.iter().copied().map(ShaderDefVal::from).collect();
                if *name == "field_refraction" {
                    defs.push("NATIVE_SCENE".into());
                }
                if *name == "native_scene_sample" {
                    defs.extend(
                        ["NATIVE_SCENE", "DEPTH_TEST", "VERTEX_COLORS"].map(ShaderDefVal::from),
                    );
                    if masked {
                        defs.push("MASKED_SCENE".into());
                    }
                }
                if let Err(error) = cache.get(0, handle.id(), &defs) {
                    let message = match error {
                        ShaderCacheError::ProcessShaderError(error) => error,
                        error => error.to_string(),
                    };
                    anyhow::bail!("{name} {depth:?}: {message}");
                }
            }
        }
    }
    Ok(())
}
