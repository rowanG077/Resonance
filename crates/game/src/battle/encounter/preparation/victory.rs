use super::*;

impl Assets {
    pub(super) fn victory_audio(
        &self,
        characters: &[CharacterKey],
        sources: &[model::ModelSource],
        voices: &battle::voice::Resolver<'_>,
        mut sound: &mut ResolveSound<'_>,
    ) -> Result<(
        Vec<battle::results::PreparedGroup>,
        BTreeMap<CharacterKey, Vec<[Option<Sound>; 2]>>,
    )> {
        let victory = &self.victory;
        let party = &self.party;
        let celebrate = self.enemies.settings.celebrate;
        let mut victory_voices = BTreeMap::new();
        if celebrate {
            for character in characters {
                let source = model::ModelSource::Party(character.clone());
                let Some(profile) = &voices.profile(source.clone())?.voices else {
                    continue;
                };
                let choices = profile
                    .victory
                    .iter()
                    .map(|pair| {
                        Ok([
                            voices.absolute_keyed(source.clone(), Some(&pair[0]), &mut sound)?,
                            voices.absolute_keyed(source.clone(), Some(&pair[1]), &mut sound)?,
                        ])
                    })
                    .collect::<Result<Vec<_>>>()?;
                if choices.iter().flatten().any(Option::is_some) {
                    victory_voices.insert(character.clone(), choices);
                }
            }
        }
        let mut groups = Vec::new();
        for group in victory.groups.iter().filter(|_| celebrate) {
            let Some(actor) = characters.iter().position(|id| id == &group.character) else {
                continue;
            };
            if !group.participants.iter().all(|id| {
                characters.contains(id)
                    && party.member(id).is_some_and(|m| m.battle_form().is_none())
            }) {
                continue;
            }
            group.validate()?;
            ensure!(
                !groups.iter().any(|row: &battle::results::PreparedGroup| row
                    .selection
                    .conflicts_with(&group.selection)),
                "ambiguous victory group priority"
            );
            ensure!(
                !groups
                    .iter()
                    .any(|row: &battle::results::PreparedGroup| row.id == VictoryGroupId(group.id)),
                "duplicate victory group identity"
            );
            if let Some(voice) =
                voices.absolute_keyed(sources[actor].clone(), group.voice.as_ref(), &mut sound)?
            {
                groups.push(battle::results::PreparedGroup {
                    id: VictoryGroupId(group.id),
                    leader: group.character.clone(),
                    participants: group.participants.clone(),
                    required_leader: group.required_leader.clone(),
                    requirements: group.requirements.clone(),
                    selection: group.selection.clone(),
                    voice,
                });
            }
        }

        Ok((groups, victory_voices))
    }
}
