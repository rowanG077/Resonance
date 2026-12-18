use super::*;
use serde_json::{Value, json};

fn pool(id: u16) -> crate::battle_rules::PoolKey {
    crate::battle_rules::PoolKey::new(format!("battle/encounter-pools/case-{id}")).unwrap()
}

fn document() -> Value {
    let mut arenas = serde_json::Map::new();
    for terrain in Terrain::ALL
        .into_iter()
        .filter(|terrain| *terrain != Terrain::Mountains)
    {
        arenas.insert(
            serde_json::to_value(terrain)
                .unwrap()
                .as_str()
                .unwrap()
                .into(),
            json!("battle/arenas/case"),
        );
    }
    let continent = json!({"arenas":arenas,"grid":vec![[0;24];18],"regions":{
        "home":{"id":0,"groups":{"grassland":[pool(11),pool(12)]}},
        "coast":{"id":1,"groups":"home"}
    }});
    json!({"default_group":pool(500),"surface_terrain":{"grassland":"grassland"},
        "docks":[{"land":{"position":[100,100],"height":20.0},"sea":{"position":[200,100]}}],
        "later_story":100,"sylvarant":continent,"tethe_alla":continent})
}

#[test]
fn named_regions_share_directly_and_later_changes_do_not_retarget_early_aliases() -> Result<()> {
    let pools = |tables: &EncounterTables, later, id, terrain| {
        tables
            .groups(World::TetheAlla, later, id, terrain)
            .unwrap()
            .pair()
            .map(Clone::clone)
    };
    let mut doc = document();
    // Equal inline rules still have independent owners for subsequent patches.
    doc["sylvarant"]["regions"]["coast"]["groups"] =
        doc["sylvarant"]["regions"]["home"]["groups"].clone();
    doc["tethe_alla"]["regions"]["home"]["later"] = json!({"grassland":[pool(21),pool(22)]});
    let tables: EncounterTables = serde_json::from_value(doc.clone())?;
    assert_eq!(
        pools(&tables, false, 1, Terrain::Grassland),
        [pool(11), pool(12)]
    );
    assert_eq!(
        pools(&tables, true, 0, Terrain::Grassland),
        [pool(21), pool(22)]
    );
    assert_eq!(
        pools(&tables, true, 1, Terrain::Grassland),
        [pool(11), pool(12)]
    );
    assert_eq!(
        pools(&tables, true, 1, Terrain::Road),
        [pool(500), pool(500)]
    );
    doc["tethe_alla"]["regions"]["coast"]["later"] = json!("home");
    doc["tethe_alla"]["surface_terrain"] = json!({"grassland":null,"road":"beach"});
    let edited: EncounterTables = serde_json::from_value(doc.clone())?;
    assert_eq!(serde_json::to_value(&edited)?, doc);
    assert_eq!(
        pools(&edited, true, 1, Terrain::Grassland),
        [pool(21), pool(22)]
    );
    assert_eq!(
        edited.terrain(World::Sylvarant, TerrainSurface::Grassland),
        Some(Terrain::Grassland)
    );
    assert_eq!(
        edited.terrain(World::TetheAlla, TerrainSurface::Grassland),
        None
    );
    assert_eq!(
        edited.terrain(World::TetheAlla, TerrainSurface::Road),
        Some(Terrain::Beach)
    );
    let reread: EncounterTables = serde_json::from_slice(&serde_json::to_vec(&edited)?)?;
    assert_eq!(
        pools(&reread, true, 1, Terrain::Grassland),
        [pool(21), pool(22)]
    );
    Ok(())
}

#[test]
fn invalid_region_references_ids_terrain_and_unused_native_fields_are_rejected() {
    for (pointer, value) in [
        ("/tethe_alla/regions/home/groups", json!("coast")),
        ("/tethe_alla/regions/coast/groups", json!("missing")),
        ("/tethe_alla/regions/coast/id", json!(0)),
        ("/sylvarant/grid/0/0", json!(3)),
        ("/sylvarant/regions/home/later", json!({})),
        ("/surface_terrain/16", json!("grassland")),
        ("/surface_terrain/grassland", json!("mountains")),
        ("/sylvarant/arenas/volcano", json!("battle/arenas/case")),
        ("/tile_loading_order", json!([])),
    ] {
        let mut doc = document();
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        let parent = doc.pointer_mut(parent).unwrap();
        if let Some(index) = parent
            .as_array_mut()
            .map(|a| &mut a[key.parse::<usize>().unwrap()])
        {
            *index = value;
        } else {
            parent[key] = value;
        }
        assert!(
            serde_json::from_value::<EncounterTables>(doc).is_err(),
            "{pointer}"
        );
    }
}
