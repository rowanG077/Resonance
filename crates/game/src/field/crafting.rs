//! Native equipment customization: one confirmed exchange at a time.
use super::FieldInput;
use crate::{
    DirectionRepeat,
    menu::{DESCRIPTION_FADE_START, Resources, fade_description},
};
use anyhow::{Context, Result};
use resonance_content::{
    field_audio::ServiceCue,
    menu_data::crafting::{Recipe, RecipeKey, VendorKey},
};
use resonance_events::input::Button;
use resonance_events::{
    Operation,
    party::{CraftError, Party},
};
use std::sync::Arc;

pub const VISIBLE_ROWS: usize = 9;
pub const INGREDIENTS_PER_PAGE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Recipes,
    Confirm { yes: bool },
    MissingMaterials,
    InventoryFull,
}

#[derive(Clone)]
pub struct Crafting {
    pub resources: Arc<Resources>,
    pub vendor: VendorKey,
    recipes: Arc<[RecipeKey]>,
    pub row: usize,
    pub ingredient_page: usize,
    pub first: usize,
    pub scroll: i8,
    pub focus: Focus,
    pub statistics: bool,
    pub fade: u8,
    pub description_previous: Option<u16>,
    pub description_opacity: u8,
    pub closed: bool,
    operation: Operation,
    closing: bool,
    description_fade: u8,
    tick: u32,
    held: [bool; 6],
    repeat: [DirectionRepeat; 6],
}

impl Crafting {
    pub(crate) fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        let mut next = self.clone();
        next.operation = fork.fork(&self.operation);
        next
    }
    pub fn open(
        vendor: VendorKey,
        resources: Arc<Resources>,
        operation: Operation,
    ) -> Result<Self> {
        let recipes = resources
            .data
            .crafting
            .vendors
            .get(&vendor)
            .context("crafting vendor is not prepared")?
            .recipes();
        Ok(Self {
            resources,
            vendor,
            recipes: recipes.into(),
            operation,
            row: 0,
            ingredient_page: 0,
            first: 0,
            scroll: 0,
            focus: Focus::Recipes,
            statistics: false,
            fade: super::shop::OPENING_FADE,
            description_previous: None,
            description_opacity: 15,
            closed: false,
            closing: false,
            description_fade: DESCRIPTION_FADE_START,
            tick: 0,
            held: [false; 6],
            repeat: Default::default(),
        })
    }
    pub fn recipes(&self) -> &[RecipeKey] {
        &self.recipes
    }
    pub fn selected(&self) -> Option<&Recipe> {
        self.recipes()
            .get(self.row)
            .and_then(|key| self.resources.data.crafting.recipes.get(key))
    }
    pub fn selected_item(&self) -> Option<u16> {
        self.selected()
            .and_then(|recipe| self.resources.data.item_ui_handle(&recipe.result).ok())
    }
    pub fn ingredient_pages(&self) -> usize {
        self.selected().map_or(0, |recipe| {
            recipe.ingredients.len().div_ceil(INGREDIENTS_PER_PAGE)
        })
    }
    fn availability(&self, party: &Party) -> Focus {
        let result = self
            .selected()
            .ok_or(CraftError::MissingMaterials)
            .and_then(|recipe| party.check_recipe(&self.resources.session, recipe));
        Self::focus(result, Focus::Confirm { yes: true })
    }
    fn focus(result: std::result::Result<(), CraftError>, success: Focus) -> Focus {
        match result {
            Ok(()) => success,
            Err(CraftError::MissingMaterials) => Focus::MissingMaterials,
            Err(CraftError::InventoryFull) => Focus::InventoryFull,
        }
    }
    pub fn step(&mut self, input: FieldInput, party: &mut Party) -> Result<Option<ServiceCue>> {
        use ServiceCue::{Cancel, Confirm, Error, Navigate, Page};
        self.tick = self.tick.wrapping_add(1);
        if self.closed {
            return Ok(None);
        }
        if self.closing {
            self.fade = self.fade.saturating_add(super::shop::SLIDE_STEP);
            if self.fade == 255 {
                self.operation
                    .complete(Some(0))
                    .map_err(anyhow::Error::msg)?;
                self.closed = true;
            }
            return Ok(None);
        }
        self.fade = self.fade.saturating_sub(super::shop::SLIDE_STEP);
        if self.fade != 0 {
            return Ok(None);
        }
        self.scroll = (self.scroll + self.scroll.signum()) % 5;
        let navigation = input.navigation();
        let held = navigation.map(|(held, _)| held);
        let [left, right, up, down, page_up, page_down] = std::array::from_fn(|i| {
            self.repeat[i].step(
                held[i],
                navigation[i].1 || (held[i] && !self.held[i]),
                self.tick,
            )
        });
        self.held = held;
        if self.description_fade == 0 {
            self.description_previous = self.selected_item();
        }
        let mut cue = if input.pressed(Button::Start) {
            self.statistics = !self.statistics;
            Some(Navigate)
        } else {
            None
        };
        if self.scroll == 0 {
            if input.pressed(Button::Cancel) {
                if self.focus == Focus::Recipes {
                    self.closing = true;
                } else {
                    self.focus = Focus::Recipes;
                }
                cue = Some(Cancel);
            } else {
                match self.focus {
                    Focus::Recipes if input.pressed(Button::Accept) => {
                        if !self.recipes().is_empty() {
                            self.focus = self.availability(party);
                            cue = Some(if matches!(self.focus, Focus::Confirm { .. }) {
                                Confirm
                            } else {
                                Error
                            });
                        } else {
                            cue = Some(Error);
                        }
                    }
                    Focus::Recipes if !self.recipes().is_empty() => {
                        let old = self.row;
                        let delta = if up {
                            -1
                        } else if down {
                            1
                        } else if page_up {
                            -(VISIBLE_ROWS as isize)
                        } else if page_down {
                            VISIBLE_ROWS as isize
                        } else {
                            0
                        };
                        let len = self.recipes().len();
                        self.scroll = crate::menu::move_list(
                            &mut self.row,
                            &mut self.first,
                            len,
                            VISIBLE_ROWS,
                            delta,
                        );
                        if page_up || page_down {
                            self.scroll = 0;
                        }
                        if old != self.row {
                            self.ingredient_page = 0;
                            cue = Some(if page_up || page_down { Page } else { Navigate });
                        } else if delta == 0 && left != right {
                            let pages = self.ingredient_pages();
                            if pages > 1 {
                                let step = if left { pages - 1 } else { 1 };
                                self.ingredient_page = (self.ingredient_page + step) % pages;
                                cue = Some(Page);
                            }
                        }
                    }
                    Focus::Confirm { yes } if input.pressed(Button::Accept) => {
                        if yes {
                            self.focus = Self::focus(
                                party.craft(&self.resources.session, self.selected().unwrap()),
                                Focus::Recipes,
                            );
                            cue = Some(if self.focus == Focus::Recipes {
                                Confirm
                            } else {
                                Error
                            });
                        } else {
                            self.focus = Focus::Recipes;
                            cue = Some(Cancel);
                        }
                    }
                    Focus::Confirm { yes } if up || down => {
                        self.focus = Focus::Confirm { yes: !yes };
                        cue = Some(Navigate);
                    }
                    Focus::MissingMaterials | Focus::InventoryFull
                        if input.pressed(Button::Accept) =>
                    {
                        self.focus = Focus::Recipes;
                        cue = Some(Cancel);
                    }
                    _ => {}
                }
            }
        }
        if self.focus == Focus::Recipes {
            let changed = self.description_previous != self.selected_item();
            self.description_opacity = fade_description(&mut self.description_fade, changed);
        }
        Ok(cue)
    }
}
