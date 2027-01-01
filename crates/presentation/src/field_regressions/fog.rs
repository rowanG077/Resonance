//! Fog updates the camera without invalidating scene materials.
use super::fixtures::*;
use super::{mission, set_mission, skip_battle};
use crate::{field_view, materials::TitleSurface};
use crate::{native::DistanceFog, test_support::TestApp};
use anyhow::Result;
use bevy::{asset::AssetPlugin, prelude::*};
use resonance_events::input::{Button, Buttons};
use resonance_game::field::FieldInput;

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn radar_updates_camera_fog_and_restores_the_room_without_material_changes() -> Result<()> {
    let package = crate::test_support::Install::new()?.field(201)?;
    let mut field = PALMACOSTA_RANCH.prepared(&package, |_| Ok(()))?;
    field.advance_until(resonance_game::field::FieldSession::player_has_control)?;
    field.party_mut().travel.sorcerers_ring = resonance_events::ring::SorcerersRing::Radar;
    let original = field.events.world.fog().cloned();
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_asset::<TitleSurface>()
        .insert_resource(crate::new_game::Session::from_field(
            field.field,
            package.into(),
        ))
        .add_systems(Update, field_view::fog);
    let camera = app.spawn_node(crate::FieldCamera);
    let _material = app
        .world_mut()
        .resource_mut::<Assets<TitleSurface>>()
        .add(TitleSurface {
            field_fog: true,
            ..default()
        });
    let mut saw_radar = false;
    for tick in 0..1800 {
        let fog = {
            let mut session = app.edit_resource::<crate::new_game::Session>();
            skip_battle(session.field_mut())?;
            session.field_mut().step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Ring, tick == 0),
                ..Default::default()
            })?;
            session.events.world.fog().cloned()
        };
        saw_radar |= fog.as_ref().is_some_and(|f| f.color == [10, 255, 10]);
        app.update();
        let view = app.component::<DistanceFog>(camera);
        let (color, start, end) = fog.as_ref().map_or(([0.; 4], 0., 0.), |f| {
            (
                [
                    f32::from(f.color[0]) / 255.,
                    f32::from(f.color[1]) / 255.,
                    f32::from(f.color[2]) / 255.,
                    1.,
                ],
                f.start,
                f.end,
            )
        });
        assert_eq!(view.color.to_linear().to_f32_array(), color);
        assert!(view.start == start && view.end == end);
        assert!(
            !app.world_mut()
                .resource_mut::<Messages<AssetEvent<TitleSurface>>>()
                .drain()
                .any(|e| matches!(e, AssetEvent::Modified { .. }))
        );
        if saw_radar && fog == original {
            return Ok(());
        }
    }
    anyhow::bail!("radar did not restore the room fog")
}

#[test]
#[ignore = "requires locally cooked Mana seal; no devices"]
fn mana_seal_finishes_and_pushes_its_fog_into_the_distance() -> Result<()> {
    let mut field = MANA_START.configured(369, |entry| {
        set_mission(entry, 0xcc, 13_600)?;
        entry.position = [0.; 3];
        entry.heading = 180.;
        Ok(())
    })?;
    let mut saw_near_fog = false;
    let battles = field.replay(|f| {
        saw_near_fog |= f.events.world.fog().is_some_and(|fog| fog.end == 25_200.);
        Ok(f.player_has_control() && mission(f, 0xcc) == 21_000)
    })?;
    assert!(saw_near_fog && battles > 0);
    // Steam keeps fog enabled after the 30-step fade before Iubaris.
    assert_eq!(
        field.events.world.fog(),
        Some(&resonance_events::camera::Fog {
            start: 0.,
            end: 60_000.,
            color: [0; 3],
        })
    );
    assert!(field.flag(203));
    Ok(())
}
