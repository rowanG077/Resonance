//! Commit complete weapon slots without exposing staging or generic geometry.
use super::*;

pub(crate) fn publish(
    state: State,
    cache: Res<EquipmentCache>,
    actors: Query<(Entity, &ActorPart)>,
    mut roots: Query<(&mut Instance, &mut Visibility)>,
    visibility: Query<&Visibility, Without<Instance>>,
    mut batches: Query<&mut Batch>,
) {
    let world = &state.events.world;
    let layers: Vec<_> = roots.iter().map(|(root, _)| root).collect();
    let mut selected = BTreeMap::new();
    for (owner, part) in &actors {
        if part.disabled {
            continue;
        }
        let Some((_, request)) = cache.request(part, world) else {
            continue;
        };
        // Once the prop breaks, its independently animated fragments own the
        // draw again. Keep the replacement ready in case the script resets it.
        if layers.iter().any(|root| {
            root.owner == owner && root.choreography.as_ref().is_some_and(|map| map.broken)
        }) {
            continue;
        }
        let next = match request {
            Request::Empty => None,
            Request::Model(item, ..) if request.complete(owner, &layers) => Some(item.clone()),
            _ => {
                // Active layers were committed together in an earlier frame.
                let mut previous = layers
                    .iter()
                    .filter(|layer| layer.owner == owner && layer.active)
                    .peekable();
                let item = previous.peek().map(|layer| layer.item.clone());
                item.filter(|_| previous.all(|layer| layer.prepared))
            }
        };
        let visible = visibility
            .get(owner)
            .is_ok_and(|v| *v != Visibility::Hidden)
            && batches
                .get(owner)
                .is_ok_and(|batch| batch.visible.contains(&true));
        selected.insert(owner, (next, visible));
        // A pending item has no generic fallback. An already drawn slot keeps
        // its previous model; a new draw holds at its birth tick until ready.
        for (root, source) in &actors {
            if source.actor == part.actor
                && source.pass == part.pass
                && let Ok(mut batch) = batches.get_mut(root)
            {
                batch.visible.fill(false);
            }
        }
    }
    for (mut root, mut visible) in &mut roots {
        let selection = selected.get(&root.owner);
        root.active = selection.is_some_and(|(item, _)| item.as_ref() == Some(&root.item));
        *visible = super::super::field_view::visibility(
            root.active && selection.is_some_and(|(_, visible)| *visible),
        );
    }
}
