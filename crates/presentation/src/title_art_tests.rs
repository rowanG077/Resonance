use super::*;
use crate::saves::title::{
    Selector,
    selector_tests::{prepared, selector, stock},
};
use crate::test_support::TestApp;

struct Fixture {
    app: App,
    row: Entity,
    logo: Entity,
}

impl Fixture {
    fn new() -> Result<Self> {
        let mut app = App::new();
        app.add_message::<AppExit>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<TitleText>>()
            .init_resource::<Assets<TitleOutput>>()
            .init_resource::<movie::Playback>()
            .init_resource::<boot::Playback>()
            .insert_resource(crate::diagnostics::Diagnostics(
                resonance_content::diagnostics::Diagnostics::new(true),
            ));
        let world = app.world_mut();
        let manifest: TitleAssets = serde_json::from_value(serde_json::json!([
            {"image":"load.ktx2","size":[152,32],"top":300,"choice":"continue",
             "selected_image":{"image":"selected.ktx2","size":[180,40]}},
            {"image":"logo.ktx2","size":[512,208],"top":24}
        ]))?;
        let images = manifest
            .iter()
            .flat_map(|art| art.images())
            .map(|_| TestApp::add_asset(world, Image::default()))
            .collect();
        let art = Art::new(&manifest, images);
        let mut quads = art
            .quads(
                Handle::default(),
                &mut world.edit_resource::<Assets<TitleText>>(),
            )
            .into_iter();
        let row = world.spawn_node(quads.next().unwrap());
        let logo = world.spawn_node(quads.next().unwrap());
        world.insert_resource(art);
        Ok(Self { app, row, logo })
    }

    fn draw(&mut self, selector: Selector) {
        self.app.insert_resource(selector);
        self.app.run_once(layout);
    }

    fn material(&self, entity: Entity) -> &TitleText {
        self.app
            .asset(&self.app.component::<MeshMaterial2d<TitleText>>(entity).0)
    }

    fn check(&self, entity: Entity, image: usize, [x, y, w, h]: [f32; 4]) {
        let transform = self.app.component::<Transform>(entity);
        resonance_content::observe! {format_args!("title image {image}");
            transform.scale => Vec3::new(w,h,1.);
            transform.translation.truncate() => Vec2::new(x,y);
            self.material(entity).source => self.app.read_resource::<Art>().images[image];
        }
    }
}

const OPACITY: &str = "menu::title_state::opacity";
const SELECTED: &str = "menu::title_state::selected";

#[test]
fn title_drawing_follows_named_choices_positions_and_actual_image_sizes() -> Result<()> {
    let mut f = Fixture::new()?;
    f.draw(stock(&[(SELECTED, 1), (OPACITY, 200)])?);
    f.check(f.row, 1, [0., -80., 180., 40.]);
    f.check(f.logo, 2, [0., 112., 512., 208.]);
    assert_eq!(
        f.material(f.row).opacity_pulse,
        Vec4::new(200. / 255., 100. / 255., 0., 0.)
    );
    assert_eq!(f.material(f.logo).opacity_pulse.y, 0.);
    f.draw(stock(&[(OPACITY, 200)])?);
    f.check(f.row, 0, [0., -76., 152., 32.]);
    for slot in &mut f.app.edit_resource::<Art>().slots {
        slot.sizes = slot.sizes.map(|size| size.map(|v| v / 4.));
    }
    f.draw(stock(&[(OPACITY, 200)])?);
    f.check(f.row, 0, [0., -64., 38., 8.]);
    f.check(f.logo, 2, [0., 190., 128., 52.]);
    Ok(())
}

#[test]
fn title_blends_growth_and_pulse_without_switching_to_the_predicted_texture() -> Result<()> {
    let mut f = Fixture::new()?;
    f.draw(stock(&[
        (SELECTED, 1),
        (OPACITY, 200),
        ("menu::title_state::pulse", 270),
        ("menu::title_state::growth[1]", 48),
    ])?);
    let future = stock(&[
        (SELECTED, 0),
        (OPACITY, 208),
        ("menu::title_state::pulse", 360),
        ("menu::title_state::growth[0]", 60),
        ("menu::title_state::growth[1]", 39),
    ])?;
    f.app.run_once(move |mut artwork: saves::title::Artwork| {
        artwork.paint(Some((future.frame().unwrap(), 0.25)))
    })?;
    f.check(f.row, 1, [0., -80., 187.5, 47.5]);
    assert_eq!(
        f.material(f.row).opacity_pulse,
        Vec4::new(202. / 255., 75. / 255., 0., 0.)
    );
    Ok(())
}

#[test]
fn title_mod_can_replace_the_controller_or_only_the_paint_program() -> Result<()> {
    let mut f = Fixture::new()?;
    f.draw(stock(&[(OPACITY, 200)])?);
    f.draw(selector(Some(
        "script menu; use game::paint; pub task run() {
            paint::frame(24.0, 32.0, 180.0, 90.0, false, false, paint::WindowStyle::Normal);
            await game::ui::next_tick();
        }",
    ))?);
    for entity in [f.row, f.logo] {
        assert_eq!(f.material(entity).opacity_pulse, Vec4::ZERO);
    }

    // Only the first strip should reappear. A bad second command must leave it intact.
    let painter = |body: &str| {
        let script = format!(
            r#"script menu;
            use game::paint;
            use game::paint::Texture;
            use menu::title_state;
            pub task run() {{ {body} }}"#
        );
        prepared(None, Some(&script), default(), &[(OPACITY, 200)])
    };
    f.draw(painter(
        r#"
        let alpha = f32(title_state::opacity) / 255.0;
        paint::texture(Texture::Layer(0, 0, alpha, 0.0), 400.0, 335.0, 160.0, 50.0);
    "#,
    )?);
    f.check(f.row, 0, [80., -95., 160., 50.]);
    assert_eq!(f.material(f.row).opacity_pulse.x, 200. / 255.);
    assert_eq!(f.material(f.logo).opacity_pulse, Vec4::ZERO);
    f.app.insert_resource(painter(
        r#"
        paint::texture(Texture::Layer(0, 1, 1.0, 0.0), 80.0, 90.0, 12.0, 12.0);
        paint::texture(Texture::Layer(1, -1, 1.0, 0.0), 80.0, 90.0, 12.0, 12.0);
    "#,
    )?);
    let error = f
        .app
        .run_once(|mut artwork: saves::title::Artwork| artwork.paint(None).unwrap_err());
    assert!(format!("{error:#}").contains("invalid title image"));
    f.check(f.row, 0, [80., -95., 160., 50.]);
    f.draw(stock(&[(OPACITY, 200)])?);
    f.check(f.row, 0, [0., -76., 152., 32.]);
    Ok(())
}
