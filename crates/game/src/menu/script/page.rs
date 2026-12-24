//! Two phases for menus that share the scene's transition and input clock.
//! Input is admitted at most once. Layout is published after all effects,
//! including opening/closing slides and automatic cursor clamping.
use super::*;

impl Host<'_> {
    pub(super) fn require_page(&self, valid: bool) -> Result<(), String> {
        if valid && self.access == Some(self.menu.page()) {
            Ok(())
        } else {
            Err(format!("page operation unavailable on {}", self.key))
        }
    }

    pub(super) fn require_update(&self) -> Result<(), String> {
        if self.pass == Pass::Update && self.frame.managed {
            Ok(())
        } else {
            Err("page mutation outside an admitted input update".into())
        }
    }
}

menu_api! {
    page::begin() -> Bool => |h, _| {
        // Scheduling is available to every controller. Privileged
        // operations independently require the admitted page.
        match h.pass {
            Pass::Start => h.pass = Pass::Layout,
            Pass::Layout | Pass::Update => {}
            _ => return Err("page::begin must start on the first layout".into()),
        }
        if h.frame.managed {
            return Err("page::begin called twice in one pass".into());
        }
        // A custom display list can use the same controller and
        // validated game operations without a separate paint task.
        h.frame.managed = true;
        scalar(h.pass == Pass::Update)
    };
    page::paint() => |h, _| {
        if h.pass == Pass::Update || h.frame.paint.is_some() {
            return Err("select paint once in the display pass".into());
        }
        let mut paint = h
            .catalog
            .paints
            .get(h.key)
            .ok_or_else(|| format!("no paint module for {}", h.key))?
            .clone();
        paint.session = h.assets().session.cloned();
        paint.context = Some(ui::PaintContext::capture(h));
        h.frame.paint = Some(paint);
        Ok(DONE)
    };
}
