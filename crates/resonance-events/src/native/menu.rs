use super::*;
use symphonia_constants::{
    CRAFTING_VENDOR_BASE, MenuCommand, NATIVE_CRAFTING_VENDOR_COUNT, NATIVE_SHOP_COUNT,
};

impl NativeHost<'_> {
    pub(super) fn request_menu(
        &mut self,
        _: NativeCall,
        args: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        use crate::menu::Target;
        use resonance_content::{
            menu_data::{crafting::Vendor, world_map::Shop},
            resources::Resource,
        };
        let target = match &args[0] {
            NativeValue::Asset(asset) if asset.family == Shop::FAMILY => {
                Target::Shop(self.resources.key::<Shop>(&args[0])?)
            }
            NativeValue::Asset(asset) if asset.family == Vendor::FAMILY => {
                Target::Crafting(self.resources.key::<Vendor>(&args[0])?)
            }
            NativeValue::Scalar(selector) if (0..NATIVE_SHOP_COUNT as i32).contains(selector) => {
                Target::Shop(self.resources.key::<Shop>(&args[0])?)
            }
            NativeValue::Scalar(selector)
                if (CRAFTING_VENDOR_BASE
                    ..CRAFTING_VENDOR_BASE + NATIVE_CRAFTING_VENDOR_COUNT as i32)
                    .contains(selector) =>
            {
                let id = NativeValue::Scalar(*selector - CRAFTING_VENDOR_BASE);
                Target::Crafting(self.resources.key::<Vendor>(&id)?)
            }
            NativeValue::Scalar(selector) => match MenuCommand::try_from(*selector)
                .map_err(|_| format!("script menu selector {selector} is not implemented"))?
            {
                MenuCommand::Main => Target::Main,
                MenuCommand::GradeShop => Target::GradeShop,
                MenuCommand::ClearSave => Target::ClearSave,
            },
            _ => return Err("resource is not a shop or crafting vendor".into()),
        };
        self.queue_menu(target)
    }

    pub(crate) fn queue_menu(
        &mut self,
        target: crate::menu::Target,
    ) -> Result<NativeResult, String> {
        require(self.world.menu_request.is_none(), "nested menu request")?;
        require(self.world.party.is_some(), "script menu requires a party")?;
        let data = self
            .resources
            .menu_data
            .as_ref()
            .ok_or("menu data is not cooked")?;
        if let crate::menu::Target::Shop(id) = &target {
            require(data.world_map.shops.contains_key(id), "shop is not cooked")?;
        }
        if let crate::menu::Target::Crafting(id) = &target {
            require(
                data.crafting.vendors.contains_key(id),
                "crafting vendor is not cooked",
            )?;
        }
        // A cancelled authored task should dismiss its screen. Original menus
        // belong to the scene and resume with the original menu register ABI.
        let operation = if self.program.authored().is_some() {
            let operation = self.operations.begin()?;
            *self.wait = Some(if matches!(target, crate::menu::Target::Script { .. }) {
                Wait::Result(operation.clone())
            } else {
                Wait::Complete(operation.clone())
            });
            operation
        } else {
            let operation = self.world.operations.begin()?;
            *self.wait = Some(Wait::Menu(operation.clone()));
            operation
        };
        self.world.menu_request = Some(crate::menu::Request { target, operation });
        Ok(NativeResult::Suspend)
    }
}
