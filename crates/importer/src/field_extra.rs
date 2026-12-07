//! Link field-local event banks to shared animation targets once the full
//! set of shared model selectors is known.
use crate::output::clip;
use crate::prelude::*;
use crate::{field_core::Field, field_models::Models, resources::Resources};
use resonance_content::{
    animation::Skeleton,
    field::{
        COLETTE_WINGS_RESOURCE,
        document::{self, Actors},
    },
};

mod catalogue;
mod legacy;
mod party_banks;
pub(crate) use catalogue::cook;
pub(crate) use legacy::motions;
