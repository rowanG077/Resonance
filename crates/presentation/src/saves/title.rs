//! Title menus share the field menu controller and artwork without a live field.
use super::*;
use crate::{
    PendingInput, audio,
    config::Preferences,
    field_ui::{MenuOverlay, Surface},
};
use resonance_content::library::Library;
use resonance_content::menu_data::CustomizeSettings;
use resonance_game::TitleAction;
use resonance_game::menu::{Command as MenuCommand, Menu, Mode, Page};
mod artwork;
mod selector;
pub(crate) use artwork::Artwork;
pub(crate) use selector::Selector;
#[cfg(test)]
pub(crate) mod selector_tests;

#[derive(Resource)]
pub(crate) struct TitleMenu(pub Menu);
impl TitleMenu {
    /// The title and both game-over paths share the same retained menu code.
    /// No player checkpoint or gameplay definitions are required.
    pub(crate) fn open(world: &World, action: TitleAction) -> Result<Self> {
        let settings = &world.resource::<Preferences>().settings;
        let title = world
            .get_resource::<crate::session_screen::Title>()
            .context("missing title content")?;
        let mut menu = match action {
            TitleAction::Load => Self::load(settings),
            TitleAction::Customize => {
                let library = title
                    .files
                    .as_ref()
                    .and_then(|files| files.library())
                    .context("missing title menu namespace")?;
                Self::customize(settings, library)?
            }
            TitleAction::NewGame => anyhow::bail!("New Game is not a title submenu"),
        };
        menu.0.ui = crate::battle::MenuMemory::retained(world);
        menu.0.install_scripts(title.menu_scripts.clone())?;
        menu.0.prime_page()?;
        Ok(menu)
    }

    pub fn load(preferences: &CustomizeSettings) -> Self {
        let mut menu = Menu::new(Page::Slots(Mode::Load), None, false);
        menu.customize.draft = preferences.clone();
        Self(menu)
    }

    pub fn customize(preferences: &CustomizeSettings, library: &Library) -> Result<Self> {
        let document = library.document_arc::<resonance_content::options::Document>(
            resonance_content::options::PATH,
        )?;
        let mut menu = Menu::title_customize(preferences.clone(), document)?;
        menu.customize
            .set_languages(library.languages(), library.audio_languages());
        Ok(Self(menu))
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Preferences>()
        .add_systems(
            FixedUpdate,
            advance
                .before(field_view::advance_live)
                .before(crate::advance),
        )
        .add_systems(Update, (prepare, render).chain().after(crate::layout))
        .add_systems(
            Update,
            preview.after(crate::layout).after(crate::start_audio),
        );
}
fn prepare(world: &mut World) {
    if world.contains_resource::<MenuOverlay>()
        || !world.contains_resource::<TitleMenu>()
            && !world
                .get_resource::<Selector>()
                .is_some_and(Selector::draws)
    {
        return;
    }
    let result = world.resource_scope(|world, mut materials: Mut<Assets<Surface>>| {
        let resident = world.resource::<loading::Resident>();
        let files = resident
            .files
            .read()
            .unwrap()
            .clone()
            .context("title menu needs prepared UI resources")?;
        let ui = world
            .get_resource::<crate::field_ui::Resident>()
            .cloned()
            .unwrap_or_default();
        MenuOverlay::load_with(
            |path| Ok(files.read(path)?.to_vec()),
            files
                .library()
                .context("title menu needs a captured library")?,
            world.resource(),
            &mut materials,
            &crate::diagnostics::policy(world),
            &ui,
        )
    });
    match result {
        Ok(overlay) => {
            world.insert_resource(overlay);
        }
        Err(error) => unavailable(world, error),
    }
}

#[allow(clippy::too_many_arguments)] // Shared input, artwork readiness, and title preferences.
fn advance(
    mut commands: Commands,
    menu: Option<ResMut<TitleMenu>>,
    memory: Option<ResMut<crate::battle::MenuMemory>>,
    selector: Option<ResMut<Selector>>,
    art: Option<Res<MenuOverlay>>,
    images: Res<Assets<Image>>,
    mut controls: ResMut<field_view::Controls>,
    mut pending: ResMut<PendingInput>,
    sounds: Res<audio::MenuSounds>,
    mut preferences: ResMut<Preferences>,
    game_over: Option<Res<crate::game_over::Active>>,
    battle_audio: Option<Res<crate::battle_audio::Playback>>,
    mut failures: field_view::Failures,
    scenario: Option<ResMut<ScenarioInput>>,
) {
    let Some(mut menu) = menu else {
        return;
    };
    if art.is_none_or(|art| !art.ready(&images)) {
        controls.wait_for_menu(Some(&menu.0));
        return;
    }
    let input = controls.consume();
    if let Some(mut scenario) = scenario {
        scenario.acknowledge_input();
    }
    let menu = &mut menu.0;
    let committed = menu.customize.committed;
    let cue = menu.step(input);
    if let Some(error) = menu.take_failure()
        && !failures.skip("title menu script", error)
    {
        return;
    }
    if !committed && menu.page() == Page::Customize && menu.customize.committed {
        if let Err(error) = preferences.commit(menu.customize.draft.clone()) {
            commands.queue(move |world: &mut World| {
                report(
                    world,
                    Err(error.context("Settings applied, but config.toml could not be saved")),
                );
            });
        }
        apply_audio(
            &sounds,
            &preferences.settings,
            preferences.settings.volumes.music,
        );
    }
    if let Some(cue) = cue {
        let result = if game_over.is_some() {
            battle_audio.map(|audio| {
                u16::try_from(cue)
                    .context("invalid load-menu sound ID")
                    .and_then(|cue| audio.system_cue(cue))
            })
        } else {
            sounds
                .control
                .as_ref()
                .map(|control| control.play(cue_name(cue)))
        };
        if let Some(Err(error)) = result
            && !failures.skip("load menu cue", error)
        {
            return;
        }
    }
    // A successful load replaces the title directly, without a closing tick.
    if (menu.closed || matches!(menu.command(), Some(MenuCommand::Load(_))))
        && let Some(mut memory) = memory
    {
        memory.ui = menu.ui.retained();
    }
    if menu.closed {
        if let Some(mut selector) = selector {
            selector.merge_retained(&menu.ui);
        }
        commands.remove_resource::<TitleMenu>();
        reset_edges(&mut pending);
    }
}
pub(crate) fn cue_name(cue: i16) -> &'static str {
    match cue {
        1 | 38 => "navigate",
        2 => "confirm",
        3 => "back",
        _ => "error",
    }
}

#[allow(clippy::too_many_arguments)] // Menu state, prepared drawing resources, and the presentation clock.
fn render(
    mut commands: Commands,
    mut prediction: ResMut<crate::field_view::Prediction>,
    display: Res<crate::display::Display>,
    menu: Option<Res<TitleMenu>>,
    selector: Option<Res<Selector>>,
    movie: Option<Res<crate::movie::Playback>>,
    boot: Option<Res<crate::boot::Playback>>,
    art: Option<ResMut<MenuOverlay>>,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
    clock: Res<crate::Clock>,
    prompt_device: Res<crate::input_icons::DeviceTracker>,
) {
    let Some(mut art) = art else {
        return;
    };
    art.set_prompt_device(prompt_device.device());
    let drawing = if let Some(menu) = menu {
        art.render(
            Some(&menu.0),
            clock.0.tick(),
            display.0,
            Some(&mut prediction),
            &mut commands,
        )
    } else {
        let hidden = movie.is_some_and(|m| m.active) || boot.is_some_and(|b| b.active());
        let frame = selector
            .as_ref()
            .filter(|_| !hidden)
            .and_then(|s| s.frame());
        art.render_script(frame, clock.0.tick(), display.0, &mut commands)
    };
    let ready = drawing.and_then(|()| art.drawn_images_ready(&images, &server));
    if let Err(error) = ready {
        art.hide(&mut commands);
        commands.queue(move |world: &mut World| unavailable(world, error));
    }
}
fn reset_edges(pending: &mut PendingInput) {
    *pending = PendingInput {
        held: pending.held,
        ..default()
    };
}

fn unavailable(world: &mut World, error: anyhow::Error) {
    if !world.contains_resource::<TitleMenu>() {
        // A broken root selector has no parent screen to return to.
        crate::diagnostics::fatal(world, "title menu artwork", error);
        return;
    }
    let scope = "load menu artwork";
    retire(world);
    reset_edges(&mut world.resource_mut::<PendingInput>());
    if let Err(error) = crate::diagnostics::policy(world).report(scope, error) {
        crate::diagnostics::fatal(world, scope, error);
    }
}

fn preview(
    menu: Option<Res<TitleMenu>>,
    session: Option<Res<new_game::Session>>,
    preferences: Res<Preferences>,
    sounds: Res<audio::MenuSounds>,
) {
    if session.is_some() {
        return;
    }
    let draft = menu
        .as_ref()
        .and_then(|m| m.0.preferences())
        .unwrap_or(&preferences.settings);
    apply_audio(&sounds, &preferences.settings, draft.volumes.music);
}

// Only the music level previews an uncommitted edit.
fn apply_audio(sounds: &audio::MenuSounds, settings: &CustomizeSettings, music: u8) {
    if let Some(control) = &sounds.control {
        control.settings(music, settings.volumes.effects, settings.stereo);
    }
}

pub(crate) fn retire(world: &mut World) {
    world.remove_resource::<TitleMenu>();
    if let Some(overlay) = world.remove_resource::<MenuOverlay>() {
        overlay.despawn(world);
    }
}

#[cfg(test)]
mod options_tests;
#[cfg(test)]
mod tests;
