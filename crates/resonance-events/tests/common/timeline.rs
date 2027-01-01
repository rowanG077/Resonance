use resonance_events::*;
use symphonia_script::{Width, vm::NativeValue};

// Integration tests extend an external type. Keep a single list of probes
// and report failures at the calling test, including inside the unit suite.
macro_rules! runtime_api {
    ($(#[$doc:meta])* $name:ident {
        $(fn $method:ident $args:tt $(-> $ret:ty)? $body:block)*
    }) => {
        $(#[$doc])*
        pub trait $name {
            $(#[track_caller] fn $method $args $(-> $ret)?;)*
        }
        impl $name for resonance_events::EventRuntime {
            $(fn $method $args $(-> $ret)? $body)*
        }
    };
}

runtime_api! {
    /// Observe the real event runtime after a relative number of scheduler updates.
    /// An update can service a wait without advancing the simulation clock.
    Timeline {
        fn after(&mut self, updates: u32) -> &mut Self {
            for update in 1..=updates {
                if let Err(error) = self.step() {
                    panic!(
                        "update {update}/{updates} at tick {} failed: {error:#}",
                        self.tick()
                    );
                }
            }
            self
        }

        fn invoke(&mut self, program: std::sync::Arc<symphonia_script::Program>) -> anyhow::Result<i32> {
            let handle = self.start_authored(program, "test::main", &[])?;
            self.step()?;
            Ok(handle)
        }
        fn expect_fault(&mut self, expected: &str) {
            let error = self.step().unwrap_err();
            assert!(format!("{error:#}").contains(expected), "expected {expected}: {error:#}");
        }
        fn transfer(&self) -> &FieldTransition {
            self.world.field_transition.as_ref().expect("missing field transfer")
        }
        fn until(&mut self, limit: u32, ready: impl Fn(&Self) -> bool) {
            for _ in 0..limit {
                if ready(self.after(1)) {
                    break;
                }
            }
        }

        fn actor_mut(&mut self, id: i32) -> &mut Actor {
            self.world.actors.get_mut(&id).expect("missing scene actor")
        }
        fn actor(&self, id: i32) -> &Actor {
            self.world.actors.get(&id).expect("missing scene actor")
        }
        fn presented(&self, id: i32) -> &Actor {
            self.world.field_model_actor(id).expect("missing presented actor")
        }
        fn animation(&self, id: i32) -> &Animation {
            self.actor(id).animation.as_ref().unwrap()
        }
        fn enemy(&self, id: i32) -> &Enemy {
            self.actor(id).enemy.as_ref().unwrap()
        }
        fn particles(&self) -> impl Iterator<Item = &effect::BillboardEffect> {
            self.world.effects.billboards.values()
        }
        fn party(&self) -> &party::Party {
            self.world.party.as_ref().unwrap()
        }
        fn has_particles(&self) -> bool {
            !self.world.effects.billboards.is_empty()
        }
        fn flag(&self, id: u16) -> bool {
            self.world.event_flags.contains(&id)
        }
        fn scalar(&self, address: u16) -> i32 {
            self.memory().read(address, Width::S32).unwrap()
        }
        fn result(&self) -> i32 {
            self.scalar(0x20)
        }

        fn confirm(&mut self, updates: u32) -> &mut Self {
            assert!(
                self.trigger(42, true).unwrap(),
                "event 42 rejected at tick {}",
                self.tick()
            );
            self.after(updates)
        }

        fn billboards(&self) -> &std::collections::BTreeMap<i32, effect::BillboardEffect> {
            &self.world.effects.billboards
        }
        fn particle(&self, id: i32) -> &effect::BillboardEffect {
            &self.billboards()[&id]
        }
        fn model_particle(&self, id: i32) -> &model_particle::ModelParticle {
            &self.world.effects.model_particles[&id]
        }
        fn ripple(&self, id: i32) -> &effect::RefractionPulse {
            &self.world.effects.refractions[&id]
        }
        fn camera(&self) -> &camera::CameraRig {
            self.world.field_camera.as_ref().unwrap()
        }
        fn media(&self) -> &skit::Media {
            self.world.skit.as_ref().unwrap().media.as_ref().unwrap()
        }
        fn audio(&self) -> &[AudioCommand] {
            &self.world.audio_commands
        }
        fn fade(&self) -> &Fade {
            self.world.fade.as_ref().unwrap()
        }
        fn dialogue(&self) -> &dialogue::Dialogue {
            &self.world.dialogue[&0]
        }
        fn flags(&self) -> Vec<u16> {
            self.world.event_flags.iter().copied().collect()
        }
        fn has_actor(&self, id: i32) -> bool {
            self.world.actors.contains_key(&id)
        }
        fn value(&self, address: u16) -> NativeValue {
            self.memory().read_value(address, Width::S32).unwrap()
        }
    }
}

/// Sample successive scheduler updates without skipping intermediate frames.
#[track_caller]
pub fn trace<T: std::fmt::Debug + PartialEq>(
    runtime: &mut EventRuntime,
    expected: impl IntoIterator<Item = T>,
    mut sample: impl FnMut(&EventRuntime) -> T,
) {
    for (frame, value) in expected.into_iter().enumerate() {
        let actual = sample(runtime.after(1));
        assert_eq!(
            actual,
            value,
            "update {} at tick {}",
            frame + 1,
            runtime.tick()
        );
    }
}
