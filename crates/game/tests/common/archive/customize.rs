//! Preserve the original wire format, including the opening pose while
//! System is sliding away and the Customize task has yet to start.
use resonance_content::menu_data::{
    ANTI_ALIASING_OPTION, GRAPHICS_BACKEND_OPTION, RESOLUTION_OPTION,
};
use resonance_game::menu::{Menu, Page};
use serde_json::{Value, json};

pub(super) fn snapshot(m: &Menu) -> Value {
    let c = &m.customize;
    let (entering, read) = super::page_state(m, Page::Customize);
    let ui = |key| read(key, 0);
    let opening = entering || m.page() == Page::Customize;
    let panel = ui("menu::customize_state::panel");
    let index = || {
        c.graphics_index(
            panel as usize,
            ui("menu::customize_state::choice"),
            ui("menu::customize_state::height"),
        )
        .unwrap()
    };
    let focus = if let Some(preview) = c.display_preview {
        json!({"DisplayConfirmation": {
            "previous": preview.previous,
            "remaining_secs": preview.remaining_secs,
            "keep": read("menu::customize_state::keep", 1) != 0,
            "revision": preview.revision,
        }})
    } else {
        match panel {
            -1 => json!({"ForgetArtes": {"yes": ui("menu::customize_state::yes") != 0}}),
            4 => json!("Colors"),
            5 => json!("Volume"),
            6 => json!("Controls"),
            _ if panel as usize == RESOLUTION_OPTION => {
                json!({"Resolution": {"choice": c.resolution_choices()[index()]}})
            }
            _ if panel as usize == ANTI_ALIASING_OPTION => {
                json!({"AntiAliasing": {"choice": c.anti_aliasing_choices()[index()]}})
            }
            _ if panel as usize == GRAPHICS_BACKEND_OPTION => {
                json!({"GraphicsBackend": {"choice": c.backend_choices()[index()]}})
            }
            _ => json!("Options"),
        }
    };
    json!({
        "page_fade": read("menu::customize_state::fade", if opening {255} else {0}),
        "page_closing": ui("menu::customize_state::closing") != 0,
        "draft": c.draft,
        "active_backend": c.active_backend,
        "backend_override": c.backend_override,
        "focus": focus,
        "row": ui("menu::customize_state::row"),
        "first": ui("menu::customize_state::first"),
        "scroll": ui("menu::customize_state::scroll"),
        "defaults": ui("menu::customize_state::defaults") != 0,
        "color_group": ui("menu::customize_state::group"),
        "color_scroll": ui("menu::customize_state::color_scroll"),
        "component": ui("menu::customize_state::component"),
        "channel": ui("menu::customize_state::channel"),
        "button": ui("menu::customize_state::button"),
        "button_first": ui("menu::customize_state::button_first"),
        "capture": m.drafts().key_capture.as_ref().map(|(_, capture)| capture),
        "binding_message": c.binding_message,
        "binding_error": m.drafts().binding_error,
        "preview_wait": ui("menu::customize_state::preview_wait"),
        "preview_shown": read("menu::customize_state::preview_shown", i32::from(opening)),
    })
}
