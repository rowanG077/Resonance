//! Each action sets the actor's update callback. All timed events in
//! that callback use the same action clock. Read them once in source
//! order for both party and enemy animations.
use super::*;

pub(super) struct Callback<'a> {
    pub image: &'a PeImage,
    pub member: u16,
    pub descriptor: u32,
    pub initializer: &'a [u8],
    pub address: u32,
    pub code: &'a [u8],
}

pub(super) struct Launch {
    pub age: u16,
    pub offset: usize,
    pub hit: u8,
    pub floor: bool,
}

pub(super) struct Notice {
    pub age: u16,
    pub duration: u16,
    pub party_only: bool,
}

pub(crate) fn calls(code: &[u8], start: u32, target: u32) -> impl Iterator<Item = usize> {
    code.windows(5).enumerate().filter_map(move |(i, op)| {
        (op[0] == 0xe8
            && u32::from_le_bytes(op[1..].try_into().unwrap())
                == target.wrapping_sub(start + i as u32 + 5))
        .then_some(i)
    })
}

/// Each action member sets its per-frame callback on the actor. Related
/// members can share the same routine. Timed schedules use ESI specifically,
/// while elemental releases can store the callback via a different register.
impl PeImage {
    pub(crate) fn martial_callback(&self, member: u16, schedule: bool) -> Result<(u32, u32, u32)> {
        let descriptor = self.word(crate::techniques::MARTIAL_HANDLERS + u32::from(member) * 4)?;
        let start = self.word(descriptor)?;
        let code = self.slice(start, if schedule { 0x200 } else { 0x121 })?;
        let store = code
            .array_windows::<7>()
            .find(|op| {
                let register = if schedule {
                    op[1] == 0x46
                } else {
                    op[1] & 0xf8 == 0x40
                };
                op[0] == 0xc7 && register && op[2] == 0x18
            })
            .context("missing martial callback")?;
        Ok((descriptor, start, word(store, 3)?))
    }
}

impl<'a> Callback<'a> {
    pub fn read(image: &'a PeImage, member: u16) -> Result<Self> {
        let (descriptor, start, address) = image.martial_callback(member, true)?;
        // The compiler places the update routine directly after its initializer.
        native!(len = address.wrapping_sub(start) as usize =>
            len <= 0x400 && image.word(descriptor + 4)? == 0x427f20, "unknown martial initializer");
        let body = image.slice(address, 0x800)?;
        let end = body
            .windows(2)
            .position(|w| w == [0x5d, 0xc3])
            .context("missing martial callback return")?;
        Ok(Self {
            image,
            member,
            descriptor,
            initializer: image.slice(start, len)?,
            address,
            code: &body[..end],
        })
    }

    pub fn calls(&self, target: u32) -> impl Iterator<Item = usize> {
        calls(self.code, self.address, target)
    }

    /// The compiler uses a signed byte for short delays. For longer delays
    /// it loads the age into the compared register a few instructions earlier.
    pub fn age(&self, at: usize) -> Result<u16> {
        let code = &self.code[..at];
        let cmp = code
            .windows(8)
            .rposition(|w| {
                w[0] == 0x66 && matches!(w[1], 0x83 | 0x39) && w[3..7] == [0xbe, 1, 0, 0]
            })
            .context("missing action clock check")?;
        if code[cmp + 1] == 0x83 {
            return Ok(u16::from(code[cmp + 7]));
        }
        let register = (code[cmp + 2] >> 3) & 7;
        let load = code[cmp.saturating_sub(14)..cmp]
            .windows(5)
            .rfind(|w| w[0] == 0xb8 + register)
            .context("missing action clock operand")?;
        Ok(u16::try_from(word(load, 1)?)?)
    }

    pub fn launches(&self) -> Result<Vec<Launch>> {
        let mut launches = Vec::new();
        for call in self.calls(0x48ca80) {
            // Each launch selects its projectile before spawning it, then assigns
            // a hit from the 28-byte rows. An omitted offset selects the first hit.
            let prefix = &self.code[..call];
            let after = lookup!(self.code[call + 15..] => "truncated projectile spawn")?;
            let hit = match after {
                [0x89, ..] => 0,
                [0x83, 0xc1 | 0xc2, offset, ..] => u32::from(*offset),
                [0x81, 0xc1 | 0xc2, ..] => word(after, 2)?,
                _ => bail!("unknown projectile hit selector"),
            };
            ensure!(
                matches!(
                    prefix,
                    [.., 0x05, _, _, _, _] | [.., 0x8d, 0x82, _, _, _, _]
                ) && hit.is_multiple_of(28),
                "invalid projectile selector"
            );
            launches.push(Launch {
                age: self.age(call)?,
                offset: word(prefix, call - 4)? as usize,
                hit: u8::try_from(hit / 28)?,
                // Holy Binds writes zero to the launch position's Y component.
                floor: prefix[call.saturating_sub(0x70)..]
                    .windows(2)
                    .any(|w| w == [0xd9, 0xee]),
            });
        }
        ensure!(!launches.is_empty(), "missing callback projectiles");
        Ok(launches)
    }

    pub fn notices(&self) -> Result<Vec<Notice>> {
        let mut notices = Vec::new();
        for call in self.calls(0x44d410) {
            // The HUD receives the actor, duration, side and label.
            // Zelos's transformation skips enemies and uses a fixed side.
            let args = &self.code[call.saturating_sub(24)..call];
            let actor = args
                .iter()
                .rposition(|&b| b == 0x56)
                .context("missing notice actor")?;
            let (duration, party_only) = match &args[actor + 1..] {
                [0x0f, 0xb6, _, 0x6a, n, ..] => (u16::from(*n), false),
                [0x0f, 0xb6, _, 0x68, ..] => (u16::try_from(word(args, actor + 5)?)?, false),
                [0x6a, n, 0x6a, 0, 0x6a, 0, ..] => (u16::from(*n), true),
                _ => bail!("unknown finisher notice arguments"),
            };
            notices.push(Notice {
                age: self.age(call)?,
                duration,
                party_only,
            });
        }
        ensure!(!notices.is_empty(), "missing finisher notices");
        Ok(notices)
    }
}
