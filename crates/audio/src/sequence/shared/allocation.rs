//! Shared slots with separate music/effect budgets and authored per-source limits.
//! Startup protects equal-priority layers until their first macro pass. Child allocation
//! also protects its parent. External sample-stream reservations are separate.
use crate::{
    data::{ScoreOrigin, VoiceSource},
    sequence::{MUSIC_VOICE_BUDGET, SOUND_EFFECT_VOICE_BUDGET, VOICE_BUDGET},
};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lease {
    pub slot: usize,
    generation: u64,
}

struct Occupant {
    lease: Lease,
    source: VoiceSource,
    priority: u16,
    age: u32,
    initialized: bool,
    handle: u32,
    group_handle: Option<u32>,
}

// At most 64 slots. Families are contiguous, root first and youngest child
// immediately after its parent. A root handle passes to the next member on
// retirement. Slot lookup stays constant time even in the audio frame loop.
pub(in crate::sequence) struct Pool {
    slots: [Option<Occupant>; VOICE_BUDGET],
    available: VecDeque<usize>,
    families: Vec<usize>,
    order: u64,
    next_handle: u32,
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            available: (0..VOICE_BUDGET).collect(),
            families: Vec::with_capacity(VOICE_BUDGET),
            order: 0,
            next_handle: 0,
        }
    }
}

impl Pool {
    fn get(&self, lease: Lease) -> Option<&Occupant> {
        self.slots[lease.slot].as_ref().filter(|v| v.lease == lease)
    }

    pub fn owns(&self, lease: Lease) -> bool {
        self.get(lease).is_some()
    }

    pub fn allocate(
        &mut self,
        source: VoiceSource,
        priority: u16,
        max_voices: u8,
    ) -> Option<Lease> {
        self.allocate_excluding(source, priority, max_voices, None)
    }

    pub fn child(&mut self, parent: Lease, priority: u16, max_voices: u8) -> Option<Lease> {
        self.allocate_excluding(self.get(parent)?.source, priority, max_voices, Some(parent))
    }

    pub fn handle(&self, lease: Lease) -> u32 {
        self.get(lease).map_or(u32::MAX, |v| v.handle)
    }

    pub fn resolve(&self, handle: u32) -> Option<Lease> {
        self.slots
            .iter()
            .flatten()
            .find(|v| v.handle == handle || v.group_handle == Some(handle))
            .map(|v| v.lease)
    }

    fn position(&self, slot: usize) -> usize {
        self.families.iter().position(|&id| id == slot).unwrap()
    }

    fn unlink(&mut self, slot: usize) {
        let index = self.position(slot);
        self.families.remove(index);
        if let Some(group) = self.slots[slot].take().unwrap().group_handle
            && let Some(&next) = self.families.get(index)
        {
            // A member already holding a group handle begins the next family.
            self.slots[next]
                .as_mut()
                .unwrap()
                .group_handle
                .get_or_insert(group);
        }
    }

    fn allocate_excluding(
        &mut self,
        source: VoiceSource,
        priority: u16,
        max_voices: u8,
        blocked: Option<Lease>,
    ) -> Option<Lease> {
        let limit = match source.origin() {
            ScoreOrigin::Sequence => MUSIC_VOICE_BUDGET,
            ScoreOrigin::SoundEffect => SOUND_EFFECT_VOICE_BUDGET,
        };
        let occupants = || self.slots.iter().flatten();
        let own_class = occupants()
            .filter(|voice| voice.source.origin() == source.origin())
            .count()
            >= limit;
        let own_source =
            occupants().filter(|voice| voice.source == source).count() >= usize::from(max_voices);
        let candidate = if !own_class && !own_source && !self.available.is_empty() {
            self.available.pop_front()
        } else {
            occupants()
                .filter(|voice| {
                    (voice.initialized || voice.priority < priority)
                        && Some(voice.lease) != blocked
                        && voice.priority <= priority
                        && (!own_class || voice.source.origin() == source.origin())
                        && (!own_source || voice.source == source)
                })
                .min_by_key(|voice| (voice.priority, voice.age, voice.lease.generation))
                .map(|voice| voice.lease.slot)
        }?;
        self.order += 1;
        if self.slots[candidate].is_some() {
            self.unlink(candidate);
        }
        let lease = Lease {
            slot: candidate,
            generation: self.order,
        };
        while self.next_handle == u32::MAX || self.resolve(self.next_handle).is_some() {
            self.next_handle = self.next_handle.wrapping_add(1);
        }
        let handle = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1);
        let index = blocked.map_or(self.families.len(), |parent| self.position(parent.slot) + 1);
        self.families.insert(index, candidate);
        self.slots[candidate] = Some(Occupant {
            lease,
            source,
            priority,
            age: 0,
            initialized: false,
            handle,
            group_handle: blocked.is_none().then_some(handle),
        });
        Some(lease)
    }

    pub fn initialize(&mut self, lease: Lease) {
        if let Some(v) = self.get(lease) {
            self.update(lease, (v.priority, v.age), true);
        }
    }

    pub fn update(&mut self, lease: Lease, priority: (u16, u32), initialized: bool) {
        if let Some(v) = self.slots[lease.slot].as_mut().filter(|v| v.lease == lease) {
            (v.priority, v.age) = priority;
            v.initialized |= initialized;
        }
    }

    pub fn free(&mut self, lease: Lease) {
        if self.owns(lease) {
            self.unlink(lease.slot);
            self.available.push_back(lease.slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEQUENCE: VoiceSource = VoiceSource::Sequence {
        group: 7,
        program: 1,
        drums: false,
    };
    const SOUND: VoiceSource = VoiceSource::SoundEffect { id: 7 };

    #[test]
    fn handles_survive_root_retirement_but_not_child_retirement_or_slot_reuse() {
        let mut pool = Pool {
            next_handle: 0xffff_fffe,
            ..Default::default()
        };
        let root = pool.allocate(SOUND, 8, 255).unwrap();
        let first = pool.child(root, 8, 255).unwrap();
        let second = pool.child(root, 8, 255).unwrap();
        let (root_key, first_key, second_key) =
            (pool.handle(root), pool.handle(first), pool.handle(second));
        assert_eq!((root_key, first_key, second_key), (0xffff_fffe, 0, 1));
        pool.free(first);
        assert_eq!(pool.resolve(first_key), None);
        pool.free(root);
        assert_eq!(pool.resolve(root_key), Some(second));
        assert_eq!(pool.resolve(second_key), Some(second));
        pool.update(second, (8, 0), true);
        let replacement = pool.allocate(SOUND, 8, 1).unwrap();
        assert_eq!(replacement.slot, second.slot);
        assert_eq!(pool.resolve(root_key), None);
        assert_eq!(pool.resolve(second_key), None);
        assert_eq!(pool.resolve(pool.handle(replacement)), Some(replacement));
        pool.free(second);
        assert!(pool.owns(replacement));
        let child = pool.child(replacement, 8, 255).unwrap();
        let grandchild = pool.child(child, 8, 255).unwrap();
        let key = pool.handle(replacement);
        pool.free(replacement);
        assert_eq!(pool.resolve(key), Some(child));
        pool.free(child);
        assert_eq!(pool.resolve(key), Some(grandchild));
        pool.free(grandchild);
        assert_eq!(pool.resolve(key), None);
    }

    #[test]
    fn source_limits_protect_startup_and_stale_owners_cannot_release_replacements() {
        let mut pool = Pool::default();
        let first = pool.allocate(SOUND, 8, 1).unwrap();
        assert!(pool.allocate(SOUND, 8, 1).is_none());
        pool.update(first, (8, 100), true);
        assert!(pool.child(first, 256, 1).is_none());
        assert!(pool.allocate(SOUND, 7, 1).is_none());
        let replacement = pool.allocate(SOUND, 8, 1).unwrap();
        assert_eq!(replacement.slot, first.slot);
        assert_ne!(replacement, first);
        pool.free(first);
        pool.update(first, (0, 0), true);
        assert!(pool.owns(replacement));
        assert!(pool.allocate(SOUND, 8, 1).is_none());
        let important = pool.allocate(SOUND, 256, 1).unwrap();
        assert!(!pool.owns(replacement));
        assert!(pool.child(important, u16::MAX, 1).is_none());
        // Program/drum identity is independent of the shared macro number.
        for source in [
            SEQUENCE,
            VoiceSource::Sequence {
                group: 7,
                program: 1,
                drums: true,
            },
        ] {
            assert!(pool.allocate(source, 8, 1).is_some());
        }
    }

    #[test]
    fn music_and_sounds_keep_their_budgets_and_replace_by_priority_then_age() {
        let mut pool = Pool::default();
        let sounds: Vec<_> = (0..SOUND_EFFECT_VOICE_BUDGET)
            .map(|_| pool.allocate(SOUND, 9, u8::MAX).unwrap())
            .collect();
        let music: Vec<_> = (0..MUSIC_VOICE_BUDGET)
            .map(|_| pool.allocate(SEQUENCE, 1, u8::MAX).unwrap())
            .collect();
        assert!(
            pool.allocate(SOUND, 9, u8::MAX).is_none(),
            "equal-priority starting layers are protected until initialized"
        );
        for (age, &lease) in sounds.iter().enumerate() {
            pool.update(lease, (9, age as u32), true);
        }
        assert!(pool.allocate(SOUND, 8, u8::MAX).is_none());
        let replacement = pool.allocate(SOUND, 10, u8::MAX).unwrap();
        assert_eq!(replacement.slot, sounds[0].slot);
        assert!(!pool.owns(sounds[0]));
        assert!(pool.owns(replacement));
        assert!(music.iter().all(|&lease| pool.owns(lease)));
        let instrument = pool.allocate(SEQUENCE, 2, u8::MAX).unwrap();
        assert_eq!(instrument.slot, music[0].slot);
        assert!(sounds[1..].iter().all(|&lease| pool.owns(lease)));
        pool.free(replacement);
        let reused = pool.allocate(SOUND, 0, u8::MAX).unwrap();
        assert_eq!(reused.slot, replacement.slot);
    }
}
