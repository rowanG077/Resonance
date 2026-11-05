//! Field choices, cooked memory-circle text and an atomic inventory/unlock operation.
use super::*;

const POINT: Type = Type::Handle("game::memory::Circle");
const MESSAGE: Type = Type::Enum {
    name: "game::memory::Message",
    variants: &[
        variant("Tutorial", 0, &[]),
        variant("Unlock", 1, &[]),
        variant("NoGem", 2, &[]),
    ],
};

fn message(h: &NativeHost<'_>, id: i32) -> Result<ResolvedMessage, String> {
    let text = &h.resources.memory_circle_text;
    let spans = match id {
        0 => &text.tutorial,
        1 => &text.unlock,
        2 => &text.no_gem,
        _ => return Err("invalid memory-circle message".into()),
    };
    if spans.is_empty() {
        return Err("memory-circle message is not cooked".into());
    }
    Ok(ResolvedMessage::from_spans(spans))
}

fn choose(
    h: &mut NativeHost<'_>,
    text: ResolvedMessage,
    first_line: u8,
    last_line: u8,
) -> Result<NativeResult, String> {
    let (notice, choice) = h.world.show_choice_notice(text, first_line, last_line)?;
    h.suspend(Wait::Choice {
        result: choice,
        window: Box::new(Wait::Complete(notice)),
    })
}

field_api! {
    #[scalar, suspends]
    memory::notice(MESSAGE, I32) => |h, a, _| {
        let text = message(h, a[0])?;
        let flags = u16::try_from(a[1]).map_err(|_| "invalid notice flags")?;
        let notice = h.world.show_notice(text, flags)?;
        h.suspend(Wait::Complete(notice))
    };
    #[scalar, suspends]
    memory::choose(MESSAGE) -> I32 => |h, a, _| {
        let text = message(h, a[0])?;
        choose(h, text, 1, 2)
    };
    #[suspends]
    field::choose(body: Type::Message, first_line: I32, last_line: I32) -> I32 => |h, a, _| {
        let (body, range) = a.split_at(Type::Message.slots());
        let text = h.message(body)?;
        let first = range[0].as_scalar()?;
        let last = range[1].as_scalar()?;
        // Scripts pass and receive one-based lines on a single page. Zero means cancel.
        if text.contains('\u{c}') {
            return Err("choices require a single page".into());
        }
        if first < 1
            || first > last
            || last > 256
            || last as usize > text.split('\n').count()
        {
            return Err("invalid choice line range".into());
        }
        let body = ResolvedMessage {
            tokens: vec![TextToken::Text { text }],
        };
        choose(h, body, (first - 1) as u8, (last - 1) as u8)
    };
    #[values]
    memory::unlock(POINT, ITEM) -> Bool => |h, a, _| {
        let point = h
            .world
            .save_points
            .get(usize::try_from(a[0].as_scalar()?).map_err(|_| "invalid memory circle")?)
            .ok_or("memory circle is missing")?;
        let flag = point.unlock_flag.ok_or("memory circle has no seal")?;
        if h.world.event_flags.contains(&flag) {
            return answer(1);
        }
        let item = h.key::<resonance_content::items::Entry>(&a[1])?;
        let party = h
            .world
            .party
            .as_mut()
            .ok_or("memory-circle party is missing")?;
        let Some(count) = party.items.get_mut(&item).filter(|count| **count > 0) else {
            return answer(0);
        };
        *count -= 1;
        if *count == 0 {
            party.items.remove(&item);
        }
        h.world.event_flags.insert(flag);
        answer(1)
    };
}
