/// The walk modifier caps travel speed independently of animation selection.
pub const MAXIMUM_WALK_SPEED: f32 = 4.;

/// Ground speed at normal playback for each locomotion clip.
pub struct Stride {
    pub walk_limit: f32,
    pub walk: f32,
    pub run: f32,
}

// GQSEAF, Iselia. In Dolphin the field player walks through speed 6
// and advances by speed/4 or speed/20 source frames per update.
// The imported clips use two animation ticks per source frame.
pub const FIELD: Stride = Stride {
    walk_limit: 6.,
    walk: 2.,
    run: 10.,
};

pub const OVERWORLD: Stride = Stride {
    walk_limit: MAXIMUM_WALK_SPEED,
    walk: 100. / 60.,
    run: 7.75,
};
