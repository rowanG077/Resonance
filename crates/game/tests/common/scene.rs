//! Exercise the real map owners, including the same event graph, clock and party.
use resonance_events::{Actor, AudioCommand, GameWorld, party::Party};
use resonance_game::{
    Live,
    field::{FieldInput, FieldSession},
    overworld,
};
use std::ops::DerefMut;
use symphonia_script::Width;

pub trait Scene: DerefMut<Target = Live> {
    type Input: Copy + Default;
    fn update(&mut self, input: Self::Input) -> anyhow::Result<()>;

    #[track_caller]
    fn send(&mut self, input: impl Into<Self::Input>) {
        if let Err(error) = self.update(input.into()) {
            panic!("scene failed on tick {}: {error:#}", self.events.tick());
        }
    }

    fn idle(&mut self) -> anyhow::Result<()> {
        self.update(Default::default())
    }

    #[track_caller]
    fn advance(&mut self, count: usize, input: impl Into<Self::Input>) {
        let input = input.into();
        for _ in 0..count {
            self.send(input);
        }
    }

    fn player(&self) -> &Actor {
        self.actor(self.world().controlled_actor)
    }
    #[track_caller]
    fn silent(&mut self, input: impl Into<Self::Input>) {
        self.send(input);
        self.world_mut().audio_commands.clear();
    }

    /// Check once before the first update and after each observed step.
    #[track_caller]
    fn poll(
        &mut self,
        limit: usize,
        ready: impl Fn(&Self) -> bool,
        mut tick: impl FnMut(&mut Self, usize),
    ) -> bool {
        for update in 0..limit {
            if ready(self) {
                return true;
            }
            tick(self, update);
        }
        ready(self)
    }

    #[track_caller]
    fn until(&mut self, limit: u32, input: Self::Input, done: impl Fn(&Self) -> bool) {
        for _ in 0..limit {
            self.send(input);
            if done(self) {
                return;
            }
        }
        panic!("condition not reached in {limit} scene updates");
    }

    // A script can pause its clock. Always advance the owner so movement,
    // input and UI run on the same updates as in the game.
    fn tick(&self) -> u32 {
        self.events.tick()
    }

    #[track_caller]
    fn after(&mut self, updates: usize) {
        self.advance(updates, Self::Input::default());
    }

    fn world_mut(&mut self) -> &mut GameWorld {
        &mut self.events.world
    }

    fn world(&self) -> &GameWorld {
        &self.events.world
    }
    fn audio(&self) -> &[AudioCommand] {
        &self.world().audio_commands
    }

    #[track_caller]
    fn party(&self) -> &Party {
        self.world().party.as_ref().expect("scene needs a party")
    }

    #[track_caller]
    fn party_mut(&mut self) -> &mut Party {
        self.world_mut()
            .party
            .as_mut()
            .expect("scene needs a party")
    }

    #[track_caller]
    fn actor(&self, id: i32) -> &Actor {
        &self.world().actors[&id]
    }

    #[track_caller]
    fn actor_mut(&mut self, id: i32) -> &mut Actor {
        self.world_mut().actors.get_mut(&id).unwrap()
    }

    #[track_caller]
    fn animation(&self, id: i32) -> &resonance_events::Animation {
        self.actor(id)
            .animation
            .as_ref()
            .expect("actor needs an animation")
    }

    #[track_caller]
    fn read_i32(&self, address: u16) -> i32 {
        self.events.memory().read(address, Width::S32).unwrap()
    }

    #[track_caller]
    fn camera(&self) -> &resonance_events::camera::CameraRig {
        self.world().field_camera.as_ref().unwrap()
    }

    fn random_state(&self) -> (u32, resonance_events::GameplayRandom) {
        (self.world().random_state, self.world().gameplay_random)
    }
}

impl Scene for FieldSession {
    type Input = FieldInput;
    fn update(&mut self, input: FieldInput) -> anyhow::Result<()> {
        self.step(input)
    }
}
impl Scene for overworld::Session {
    type Input = overworld::Input;
    fn update(&mut self, input: overworld::Input) -> anyhow::Result<()> {
        self.step(input).map(drop)
    }
}
