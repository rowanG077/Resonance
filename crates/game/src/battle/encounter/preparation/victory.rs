use super::*;
use resonance_content::Required;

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
        use battle::results::PreparedGroup;
        use resonance_content::sound::Role;
        let mut groups = Vec::<PreparedGroup>::new();
        let mut victory_voices = BTreeMap::new();
        if !self.enemies.settings.celebrate {
            return Ok((groups, victory_voices));
        }
        let party = &self.party;
        for (index, character) in characters.iter().enumerate() {
            let Some(profile) = voices.available_voices(&sources[index])? else {
                continue;
            };
            let mut line =
                |key: &resonance_content::sound::Key| sound(voices.sound(key, Role::ActionVoice)?);
            let mut choices = Vec::new();
            for [first, second] in &profile.victory {
                choices.push([line(first)?, line(second)?]);
            }
            if choices.iter().flatten().any(Option::is_some) {
                victory_voices.insert(character.clone(), choices);
            }
        }
        for group in &self.victory.groups {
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
            (!groups
                .iter()
                .any(|row| row.selection.conflicts_with(&group.selection)))
            .require("ambiguous victory group priority")?;
            (!groups.iter().any(|row| row.id == group.id))
                .require("duplicate victory group identity")?;
            if let Some(voice) =
                voices.absolute_keyed(&sources[actor], group.voice.as_ref(), &mut sound)?
            {
                groups.push(group.clone().try_map(|_| Ok::<_, anyhow::Error>(voice))?);
            }
        }

        Ok((groups, victory_voices))
    }
}
