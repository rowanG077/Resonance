#[path = "../../src/scenarios.rs"]
mod scenarios;

use symphonia_script::vm::{Fault, Host, Memory, RunEvent, Vm, VmError};

// A session preserves the same host and memory across calls, waits and retries.
#[derive(Default)]
pub struct Session<H> {
    pub host: H,
    pub memory: Memory,
}
impl<H: Host> Session<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            memory: Memory::default(),
        }
    }

    #[track_caller]
    pub fn event(&mut self, vm: &mut Vm, budget: u32) -> RunEvent {
        vm.run(&mut self.host, &mut self.memory, budget)
            .unwrap()
            .event
    }
    #[track_caller]
    pub fn fault(&mut self, vm: &mut Vm, budget: u32) -> VmError {
        vm.run(&mut self.host, &mut self.memory, budget)
            .unwrap_err()
    }
    pub fn reply(&mut self, vm: &mut Vm, value: Option<i32>) -> Result<(), Fault> {
        vm.complete(value, &mut self.memory).map_err(|e| e.fault)
    }
}
