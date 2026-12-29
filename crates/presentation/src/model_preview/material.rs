use bevy::prelude::*;
/// Preview models are ordinary title surfaces on their own render layer, so
/// they share the field's streamed records, pipelines and native draws. Field
/// warm-up only waits for the field's cameras, which do not see that layer.
pub(crate) type Surface = crate::materials::TitleSurface;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Transition {
    pub shade: f32,
    pub dissolve: u8,
    pub flash: u8,
}

#[derive(Asset, TypePath, Debug, Default, Clone)]
pub(crate) struct Composite {
    pub image: Handle<Image>,
    pub opacity: f32,
    pub previous: Option<Handle<Image>>,
    pub transition: Transition,
}
impl Composite {
    pub(crate) fn params(&self) -> [f32; 4] {
        [
            self.opacity,
            self.previous
                .as_ref()
                .map_or(0., |_| f32::from(self.transition.dissolve) / 255.),
            f32::from(self.transition.flash) / 255.,
            self.transition.shade,
        ]
    }
}
