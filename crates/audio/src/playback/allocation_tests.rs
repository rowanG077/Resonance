//! Allocation instrumentation is test-only and local to the callback's thread.
use super::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    time::Duration,
};
thread_local! {
    static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}
fn count(allocations: usize, deallocations: usize) {
    let _ = COUNTS.try_with(|cell| {
        if let Some((a, d)) = cell.get() {
            cell.set(Some((a + allocations, d + deallocations)));
        }
    });
}
struct Counting;
#[global_allocator]
static ALLOCATOR: Counting = Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(1, 0);
        // SAFETY: this allocator forwards the unchanged layout to System.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(0, 1);
        // SAFETY: pointer and layout came from the same forwarding allocator.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[test]
fn callback_allocates_and_deallocates_nothing_when_playing_muted_or_starved() {
    let (ring, _, mixer) = Output::pair();
    drop(ring.start_identity(mixer));
    let mut live = Callback::new(ring.clone(), false);
    let mut muted = Callback::new(ring.clone(), true);
    let mut samples = [0.; 512];
    COUNTS.set(Some((0, 0)));
    for _ in 0..10 {
        live.render(&mut samples, 2, Duration::ZERO, |s| s);
        muted.render(&mut samples, 2, Duration::ZERO, |s| s);
    }
    let observed = COUNTS.take();
    assert_eq!(observed, Some((0, 0)));
    assert!(ring.diagnostics().underrun_frames > 0);
}
