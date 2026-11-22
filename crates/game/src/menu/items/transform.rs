use super::*;
use symphonia_constants::ServiceCue;

#[derive(Default, serde::Serialize, Clone)]
pub struct Transform {
    pub original_row: usize,
    pub original_first: usize,
    pub result: Option<u16>,
}

impl Menu {
    pub(super) fn open_transformation(&mut self, bottle: u16) -> ServiceCue {
        self.inventory.focus = Focus::Transform(bottle);
        if self.inventory_items().is_empty() {
            self.inventory.focus = Focus::List;
            match self
                .resources
                .as_ref()
                .unwrap()
                .data
                .label("transform_empty")
            {
                Ok(text) => self.inventory.notice = Some(text.to_owned()),
                Err(error) => self.report_failure("Item description unavailable", error),
            }
            return ServiceCue::Error;
        }
        let state = &mut self.inventory;
        state.transform = Transform {
            original_row: state.row,
            original_first: state.first,
            result: None,
        };
        state.row = 0;
        state.first = 0;
        state.target_closing = false;
        ServiceCue::Confirm
    }

    pub(super) fn close_transformation(&mut self) {
        let state = &mut self.inventory;
        state.target_closing = true;
        state.row = state.transform.original_row;
        state.first = state.transform.original_first;
        self.inventory.clamp(self.inventory_items().len());
        if self.inventory.transform.result.is_some() {
            // The result stays visible over the restored row during the closing slide.
            let id = self
                .inventory_items()
                .get(self.inventory.row)
                .copied()
                .unwrap_or(0);
            self.inventory.notice = self.transformation_message(id).ok();
        }
    }

    fn transformation_message(&self, id: u16) -> anyhow::Result<String> {
        let data = &self.resources.as_ref().unwrap().data;
        let target = data
            .item_ui(id)
            .context("unknown item UI handle")?
            .transforms_to
            .as_ref()
            .context("item does not transform")?;
        Ok(data
            .label("transformed")?
            .replace("%s", &data.item_text(target)?.name))
    }

    pub(super) fn preview_transformation(&mut self, id: u16) -> ServiceCue {
        let resources = self.resources.as_ref().unwrap();
        let Some(target) = resources
            .data
            .item_ui(id)
            .and_then(|item| item.transforms_to.as_ref())
        else {
            return ServiceCue::Error;
        };
        let party = self.party();
        if party.items.get(target).copied().unwrap_or(0)
            >= party.item_limit(&resources.session.items[target])
        {
            match resources.data.label("transform_full") {
                Ok(text) => self.inventory.notice = Some(text.to_owned()),
                Err(error) => self.report_failure("Item description unavailable", error),
            }
            return ServiceCue::Error;
        }
        match self.transformation_message(id) {
            Ok(message) => {
                self.inventory.transform.result = Some(id);
                self.inventory.notice = Some(message);
                ServiceCue::Confirm
            }
            Err(error) => {
                self.report_failure("Item description unavailable", error);
                ServiceCue::Error
            }
        }
    }

    pub(super) fn finish_transformation(&mut self, id: u16) -> Option<ServiceCue> {
        let Focus::Transform(bottle) = self.inventory.focus else {
            unreachable!("transformation result outside its picker")
        };
        let resources = self.resources.as_ref().unwrap();
        let party = &mut self.checkpoint.as_mut().unwrap().progress_mut().party;
        let result = party
            .transform_item(
                &resources.session,
                &resources.data,
                resources.data.item_ui_key(bottle)?,
                resources.data.item_ui_key(id)?,
            )
            .map(|changed| changed.then_some(ServiceCue::Confirm));
        if matches!(result, Ok(Some(_))) {
            if !party
                .items
                .contains_key(resources.data.item_ui_key(bottle)?)
                || self.inventory_items().is_empty()
            {
                self.close_transformation();
            } else {
                self.inventory.transform.result = None;
                self.inventory.notice = None;
            }
        }
        self.item_result(result)
    }
}
