#[cfg(test)]
mod tests {
    use crate::{check, field::document::Model, model_preview::ModelPreview};
    use anyhow::Result;
    use serde_json::{Value, json};

    fn model() -> Value {
        let body = json!({
            "mesh":"model/body.glb",
            "textures":["model/art.ktx2"],
            "clips":[
                {"motion":"model/idle.glb","resource_slot":12},
                {"motion":"model/idle.glb","resource_slot":36}
            ],
            "secondary_motion":[{"name":"hair","joints":[{"node":"hair-root","gravity":0.3,"damping":0.8},{"node":"hair-tip","gravity":0.3,"damping":0.8}]}]
        });
        let mut outline = body.clone();
        outline["mesh"] = "model/outline.glb".into();
        outline["resource"] = 1.into();
        outline["outline_color"] = json!([0, 0, 0, 127]);
        json!({"parts":[body, outline]})
    }

    #[test]
    fn shared_settings_expand_without_changing_part_order_or_clip_targets() -> Result<()> {
        let prepared: Model = check::exact(model())?;
        let [body, outline] = &prepared.parts[..] else {
            panic!("expected body and outline")
        };
        crate::observe!("body and outline";
            (body.resource, outline.resource) => (0, 1);
            body.textures => outline.textures;
            body.clips => outline.clips;
            body.clips.iter().map(|c| c.resource_slot).eq([12,36]);
            body.secondary_motion => outline.secondary_motion;
        );
        Ok(())
    }

    #[test]
    fn edits_to_shared_settings_propagate_and_empty_overrides_stay_empty() -> Result<()> {
        let files = crate::library::tests::Fixture::new();
        let key = crate::field::document::ModelKey::new("models/field/test")?;
        files.base(&key.entry_path(), model());
        files.change(
            "mod",
            "models/field/test/model.patch.sym",
            "FieldModel",
            r#"
            for i in 0 .. 2 { value.parts[i].textures[0] = "model/modded.ktx2"; }
            value.parts[1].clips = [];
            value.parts[1].secondary_motion = [];
        "#,
        );
        let prepared = files.snapshot(&["mod"])?.capture_resource(&key)?;
        crate::observe!("shared textures and per-part motion";
            prepared.parts.iter().all(|p| p.textures == ["model/modded.ktx2"]);
            prepared.parts[0].clips.len() => 2;
            prepared.parts[1].clips.is_empty();
            prepared.parts[1].secondary_motion.is_empty();
        );
        let written = serde_json::to_value(&prepared)?;
        assert!(written["parts"][1].get("clips").is_none());
        assert!(written["parts"][1].get("secondary_motion").is_none());
        let roundtrip: Model = serde_json::from_value(written)?;
        assert!(roundtrip.parts[1].clips.is_empty());
        assert!(roundtrip.parts[1].secondary_motion.is_empty());
        Ok(())
    }

    #[test]
    fn previews_and_attachments_share_settings_but_keep_independent_placement() -> Result<()> {
        let mut parts = model()["parts"].take();
        let attachment: crate::battle_model::document::Model = check::exact(json!({
            "layers":parts, "independent_layers":[1]
        }))?;
        parts[1]["attached_to"] = "hand".into();
        let preview: ModelPreview =
            serde_json::from_value(json!({"parts":parts,"scale":2,"elevation":3}))?;
        crate::observe!("preview and attachment placement";
            (preview.scale, preview.elevation) => (2.,3.);
            preview.parts[1].attached_to.as_deref() => Some("hand");
            attachment.layers[1].scene.resource => 1;
            attachment.independent_layers.contains(&1);
        );
        Ok(())
    }

    #[test]
    fn unrelated_values_and_unknown_shared_settings_are_rejected() {
        check::reject_changes::<Model>(
            &model(),
            [
                ("/shared", json!({"unknown":[]})),
                ("/shared", json!({"mesh":"model/body.glb"})),
                ("/unused", json!(true)),
            ],
        );
        let source = check::changed(&model(), "/parts/0/misspelled", 15.into());
        let error = check::normalized::<Model>(source).unwrap_err();
        assert!(error.to_string().contains("misspelled"), "{error}");
    }
}
