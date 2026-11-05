//! Runtime fixtures shared by bytecode, authored field and battle scenarios.
#[path = "bytecode.rs"]
pub mod bytecode;
#[path = "formation.rs"]
pub mod formation;

use resonance_events::*;
use symphonia_script::{Width, vm::NativeValue};

// Copy the native result register into script memory before the next call overwrites it.
pub fn save_result(code: &mut Vec<u16>, address: u16) {
    code.extend([0x3000, 0x1200, address, 0x1200, 0x20, 0x3010, 0x3000]);
}

// Use the native call names directly, or pass prepared arguments with Call(..args).
// Lower-case operations handle the VM stack between calls.
macro_rules! commands {
    () => { vec![0x20ff] };
    ($($call:ident $args:tt),+ $(,)?) => {{
        let mut code = Vec::new();
        $(commands!(@append code $call $args);)+
        code.push(0x20ff);
        code
    }};
    // The VM pops the top stack value into its expression register on Calculate(0).
    (@append $code:ident evaluate ()) => { $code.push(0x3000) };
    (@append $code:ident save_result ($addr:expr)) => {
        $crate::scene::save_result(&mut $code, $addr)
    };
    (@append $code:ident $call:ident (..$args:expr)) => {
        $crate::scene::bytecode::native(&mut $code, symphonia_script::NativeCall::$call, &$args)
    };
    (@append $code:ident $call:ident ($($arg:expr),* $(,)?)) => {
        let op = symphonia_script::NativeCall::$call;
        $crate::scene::bytecode::native(&mut $code, op, &[$($arg),*]);
    };
}
pub(crate) use commands;

/// Observe the real event runtime after a relative number of scheduler updates.
/// An update can service a wait without advancing the simulation clock.
pub trait Scene {
    #[track_caller]
    fn after(&mut self, updates: u32) -> &mut Self;
    #[track_caller]
    fn confirm(&mut self, updates: u32) -> &mut Self;
    #[track_caller]
    fn until(&mut self, limit: u32, ready: impl Fn(&Self) -> bool);
    #[track_caller]
    fn actor_mut(&mut self, id: i32) -> &mut Actor;
    #[track_caller]
    fn actor(&self, id: i32) -> &Actor;
    #[track_caller]
    fn animation(&self, id: i32) -> &Animation;
    #[track_caller]
    fn enemy(&self, id: i32) -> &Enemy;
    #[track_caller]
    fn particle(&self, id: i32) -> &effect::BillboardEffect;
    fn particles(&self) -> impl Iterator<Item = &effect::BillboardEffect>;
    #[track_caller]
    fn camera(&self) -> &camera::CameraRig;
    #[track_caller]
    fn party(&self) -> &party::Party;
    #[track_caller]
    fn media(&self) -> &skit::Media;
    fn audio(&self) -> &[AudioCommand];
    #[track_caller]
    fn fade(&self) -> &Fade;
    #[track_caller]
    fn dialogue(&self) -> &dialogue::Dialogue;
    fn flags(&self) -> Vec<u16>;
    fn has_actor(&self, id: i32) -> bool;
    fn has_particles(&self) -> bool;
    fn flag(&self, id: u16) -> bool;
    #[track_caller]
    fn scalar(&self, address: u16) -> i32;
    #[track_caller]
    fn value(&self, address: u16) -> NativeValue;
    #[track_caller]
    fn result(&self) -> i32 {
        self.scalar(0x20)
    }
}

impl Scene for EventRuntime {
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

    fn confirm(&mut self, updates: u32) -> &mut Self {
        assert!(
            self.trigger(42, true).unwrap(),
            "event 42 rejected at tick {}",
            self.tick()
        );
        self.after(updates)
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
    fn animation(&self, id: i32) -> &Animation {
        self.actor(id).animation.as_ref().unwrap()
    }
    fn enemy(&self, id: i32) -> &Enemy {
        self.actor(id).enemy.as_ref().unwrap()
    }
    fn particle(&self, id: i32) -> &effect::BillboardEffect {
        &self.world.billboards[&id]
    }
    fn particles(&self) -> impl Iterator<Item = &effect::BillboardEffect> {
        self.world.billboards.values()
    }
    fn camera(&self) -> &camera::CameraRig {
        self.world.field_camera.as_ref().unwrap()
    }
    fn party(&self) -> &party::Party {
        self.world.party.as_ref().unwrap()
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
    fn has_particles(&self) -> bool {
        !self.world.billboards.is_empty()
    }
    fn flag(&self, id: u16) -> bool {
        self.world.event_flags.contains(&id)
    }
    fn scalar(&self, address: u16) -> i32 {
        self.memory().read(address, Width::S32).unwrap()
    }
    fn value(&self, address: u16) -> NativeValue {
        self.memory().read_value(address, Width::S32).unwrap()
    }
}

/// Advance a running scene and compare all observations at each boundary, in
/// order. A bare expression must be true. Times are relative scheduler updates.
macro_rules! checkpoints {
    ($runtime:ident; $(
        $phase:ident $(($updates:expr))? : $($actual:expr $(=> $expected:expr)?),+;
    )+) => {{
        $(
            checkpoints!(@advance $runtime, $phase $(($updates))?);
            $(checkpoints!(@check $runtime, $actual $(=> $expected)?);)+
        )+
    }};
    (@advance $runtime:ident, now) => {};
    (@advance $runtime:ident, after($n:expr)) => { $runtime.after($n); };
    (@advance $runtime:ident, confirm($n:expr)) => { $runtime.confirm($n); };
    (@check $runtime:ident, $actual:expr => $expected:expr) => {
        assert_eq!($actual, $expected, "{} at tick {}", stringify!($actual), $runtime.tick());
    };
    (@check $runtime:ident, $actual:expr) => {
        assert!($actual, "{} at tick {}", stringify!($actual), $runtime.tick());
    };
}
pub(crate) use checkpoints;
