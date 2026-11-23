//! Two phases for menus that share the scene's transition and input clock.
//! Input is admitted at most once. Layout is published after all effects,
//! including opening/closing slides and automatic cursor clamping.
use super::*;

impl Host<'_> {
    pub(super) fn require_page(&self, valid: bool) -> Reply<()> {
        reject!(
            !valid || self.access != Some(self.menu.page()),
            format!("page operation unavailable on {}", self.key)
        );
        Ok(())
    }

    pub(super) fn require_update(&self) -> Reply<()> {
        reject!(
            self.pass != Pass::Update || !self.frame.managed,
            "page mutation outside an admitted input update"
        );
        Ok(())
    }
}

menu_api! {
    page::begin() -> Bool => |h| {
        // Scheduling is available to every controller. Privileged
        // operations independently require the admitted page.
        match h.pass {
            Pass::Start => h.pass = Pass::Layout,
            Pass::Layout | Pass::Update => {}
            _ => return Err("page::begin must start on the first layout".into()),
        }
        reject!(h.frame.managed, "page::begin called twice in one pass");
        // A custom display list can use the same controller and
        // validated game operations without a separate paint task.
        h.frame.managed = true;
        h.pass == Pass::Update
    };
    page::paint() => |h| {
        reject!(h.pass == Pass::Update || h.frame.paint.is_some(), "select paint once in the display pass");
        let mut paint = h.catalog.paints.get(h.key).cloned()
            .ok_or_else(|| format!("no paint module for {}", h.key))?;
        paint.session = h.assets().session.cloned();
        paint.context = Some(ui::PaintContext::capture(h));
        h.frame.paint = Some(paint);
    };
}
