#[cfg(test)]
mod tests {
    use crate::{SceneMaterial, check};
    use serde_json::json;

    use crate::ScenePart as Part;
    use anyhow::Result;

    #[test]
    fn alpha_cutoff_keeps_existing_documents_and_grouped_overrides() -> Result<()> {
        let plain: SceneMaterial = check::exact(json!({"draw_order":0}))?;
        assert_eq!(plain.alpha_cutoff, 1);
        let input = json!({"mesh":"models/example.glb","materials":[{"draw_order":0,"alpha_cutoff":129},{"draw_order":1,"alpha_cutoff":129}]});
        let part: Part = check::exact(input)?;
        assert!(part.materials.iter().all(|m| m.alpha_cutoff == 129));
        Ok(())
    }

    #[test]
    fn grouped_edits_preserve_mesh_order_draw_priority_and_sampler_exceptions() -> Result<()> {
        let input = json!({"mesh":"models/example.glb","materials": [
            {"draw_order":65539,"color":{"texture":1}},
            {"draw_order":1,"image":"capture","vertex_color":false,"blend":true,
             "depth_write":false,"cull":"none"},
            {"draw_order":65536,"color":{"texture":1}},
            {"draw_order":65540,"color":{"texture":1}},
            {"draw_order":4,"color":{"texture":2,"wrap_u":"clamp","wrap_v":"mirror",
             "nearest_min":true,"nearest_mag":true},"multiply":{"texture":0},"cull":"front"}
        ]});
        let part: Part = check::exact(input.clone())?;
        let order = part.materials.iter().map(|m| m.draw_order);
        assert!(order.eq([65539, 1, 65536, 65540, 4]));
        let mut edit = input;
        for i in [0, 2, 3] {
            edit["materials"][i]["color"]["texture"] = json!(7);
        }
        let changed: Part = check::exact(edit)?;
        for (index, material) in changed.materials.iter().enumerate() {
            if [1, 4].contains(&index) {
                assert_eq!(material, &part.materials[index]);
            } else {
                assert_eq!(material.color.as_ref().unwrap().texture, 7);
            }
        }
        Ok(())
    }

    #[test]
    fn missing_duplicate_and_invalid_mesh_bindings_are_rejected() {
        for bindings in [
            json!([{}]),
            json!([{"meshes":[0,0],"draw_order":0}]),
            json!([{"draw_order":0},{"meshes":[0],"draw_order":0}]),
            json!([{"draw_order":[4]}]),
            json!([{"draw_order":4294967296_u64}]),
            json!([{"color":{"texture":0}}]),
        ] {
            let input = json!({"mesh":"models/example.glb","materials":bindings});
            crate::check::unreadable::<Part>(&input);
            assert!(check::decoded::<Part>(input).is_err());
        }
    }
}
