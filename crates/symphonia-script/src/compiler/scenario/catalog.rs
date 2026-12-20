use crate::compiler::{Checked, ScriptKind, SourceResolver, syntax};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};
use symphonia_constants::*;

#[derive(PartialEq, Eq)]
pub(super) enum Spelling {
    Numeric,
    Symbolic,
    PartialMask,
    IndexedBase,
}

/// The actual generated .sym definitions, shared by decompilation and checking.
/// Numeric identities are never inferred from an unrelated equal-valued enum.
#[derive(Default)]
pub struct Definitions {
    pub(super) asset_roots: BTreeMap<&'static str, &'static str>,
    pub(super) global_domains: BTreeMap<i32, &'static str>,
    symbols: BTreeMap<Arc<str>, i32>,
    domains: BTreeMap<String, BTreeMap<i32, Arc<str>>>,
}

impl Definitions {
    /// Let the content schema disambiguate parameters accepting multiple families.
    pub fn register_asset_root(&mut self, family: &'static str, root: &'static str) {
        self.asset_roots.insert(family, root);
    }

    pub fn from_sources(sources: &impl SourceResolver) -> Checked<Self> {
        Self::from_resolver(|module| sources.source(module))
    }

    /// Borrow the standard modules directly from an archive or a set of files.
    pub fn from_resolver<'a>(mut resolve: impl FnMut(&str) -> Option<&'a str>) -> Checked<Self> {
        let mut result = Self::default();
        for &module in SCRIPT_MODULES {
            let path = format!("std::{module}");
            let Some(source) = resolve(&path) else {
                continue;
            };
            let parsed = syntax::parse(&path, source)?;
            if parsed.kind != ScriptKind::Library {
                return Err(super::error(format!("{path} must declare script library")));
            }
            for enumeration in parsed.enums.into_iter().filter(|e| e.public) {
                let domain = format!("{module}::{}", enumeration.name);
                let Entry::Vacant(entry) = result.domains.entry(domain.clone()) else {
                    return enumeration.at.reject("duplicate constant enum");
                };
                let members = entry.insert(BTreeMap::new());
                for (name, payload, value) in enumeration.variants {
                    if !payload.is_empty() {
                        continue;
                    }
                    let symbol: Arc<str> = format!("{domain}::{name}").into();
                    result.symbols.insert(symbol.clone(), value);
                    members.insert(value, symbol);
                    if domain == GlobalId::SCRIPT_DOMAIN
                        && let Some((address, domain)) = global_domain(value)
                    {
                        result.global_domains.insert(address, domain);
                    }
                }
            }
        }
        Ok(result)
    }

    pub(super) fn require(&self, domain: &str) -> Checked {
        if self.domains.contains_key(domain) {
            Ok(())
        } else {
            Err(super::error(format!(
                "missing std::{domain} definitions required for readable decompilation"
            )))
        }
    }

    pub(super) fn value(&self, symbol: &str) -> Option<i32> {
        self.symbols
            .get(symbol.strip_prefix("std::").unwrap_or(symbol))
            .copied()
    }

    pub(super) fn name(&self, domain: &str, value: i32) -> Option<&str> {
        self.domains.get(domain)?.get(&value).map(AsRef::as_ref)
    }

    /// A narrower domain applies only when it declares this exact member.
    /// Use the same rule for copied literals, direct calls and comparisons.
    pub(super) fn scoped(&self, domain: &str, context: super::Context, value: i32) -> Option<&str> {
        use super::Context::*;
        let key = match (context, domain) {
            (World, StoryFlag::SCRIPT_DOMAIN) => "story::WorldFlag".to_owned(),
            (FieldScene(field @ 0..=9999), domain) => {
                let (module, suffix) = match domain {
                    StoryFlag::SCRIPT_DOMAIN => ("story", "Flag"),
                    StoryFlagBase::SCRIPT_DOMAIN => ("story", "FlagBase"),
                    StoryStage::SCRIPT_DOMAIN => ("story", "StoryStage"),
                    FieldModelId::SCRIPT_DOMAIN => ("resources", "ModelId"),
                    _ => return None,
                };
                format!("{module}::Field{field:04}{suffix}")
            }
            _ => return None,
        };
        let (domain, members) = self.domains.get_key_value(&key)?;
        members.contains_key(&value).then_some(domain)
    }

    /// The exact spelling takes precedence over a derived upper bound,
    /// including when the upper anchor belongs to a field-specific stage.
    pub(super) fn comparison<'a>(
        &'a self,
        domain: &'a str,
        context: super::Context,
        value: i32,
        allow_bound: bool,
    ) -> (&'a str, bool) {
        let resolve = |n| {
            if domain == StoryStage::SCRIPT_DOMAIN {
                self.scoped(domain, context, n).unwrap_or(domain)
            } else {
                domain
            }
        };
        let exact = resolve(value);
        if allow_bound
            && domain.starts_with("story::")
            && domain.ends_with("Stage")
            && self.name(exact, value).is_none()
            && let Some(anchor) = value.checked_add(1)
        {
            let scoped = resolve(anchor);
            if self.name(scoped, anchor).is_some() {
                return (scoped, true);
            }
        }
        (exact, false)
    }

    pub(super) fn spelling(
        &self,
        domain: &str,
        value: i32,
        allow_bound_before: bool,
    ) -> Option<(String, Spelling)> {
        if let Some(name) = self.name(domain, value) {
            return Some((name.into(), Spelling::Symbolic));
        }
        if allow_bound_before {
            let anchor = self.name(domain, value.checked_add(1)?)?;
            return Some((format!("bound_before({anchor})"), Spelling::Symbolic));
        }
        if domain == VoiceArchiveReference::SCRIPT_DOMAIN {
            let base = value & !0xffff;
            return self.name(domain, base).map(|name| {
                (
                    format!("voice_archive({name}, {})", value as u32 & 0xffff),
                    Spelling::Symbolic,
                )
            });
        }
        if !matches!(
            domain,
            DialogueFlag::SCRIPT_DOMAIN | AnimationFlag::SCRIPT_DOMAIN
        ) || value < 0
        {
            return None;
        }
        let mut remaining = value as u32;
        let mut parts = Vec::new();
        for bit in 0..31 {
            let mask = 1u32 << bit;
            if remaining & mask != 0
                && let Some(name) = self.name(domain, mask as i32)
            {
                parts.push(name.to_owned());
                remaining &= !mask;
            }
        }
        if parts.is_empty() {
            return None;
        }
        let spelling = if remaining == 0 {
            Spelling::Symbolic
        } else {
            parts.push(format!("0x{remaining:X}"));
            Spelling::PartialMask
        };
        Some((format!("flags({})", parts.join(", ")), spelling))
    }
}

/// Bind quest words once for all scripts and messages using these definitions.
/// New counters remain ordinary scalars until their meaning has been reviewed.
fn global_domain(index: i32) -> Option<(i32, &'static str)> {
    use symphonia_constants::GlobalId::{self, *};
    let word = GlobalId::try_from(index).ok()?;
    let domain = match word {
        Story => StoryStage::SCRIPT_DOMAIN,
        ColetteAngelProgress => ColetteAngelStage::SCRIPT_DOMAIN,
        WorldMusicBank => MusicBankId::SCRIPT_DOMAIN,
        PalmacostaRanchAssaultRoute => PalmacostaRanchAssaultStage::SCRIPT_DOMAIN,
        PalmacostaRanchDorrRoute => PalmacostaRanchDorrStage::SCRIPT_DOMAIN,
        FireSealProgress => FireSealStage::SCRIPT_DOMAIN,
        WaterSealProgress => WaterSealStage::SCRIPT_DOMAIN,
        WindSealProgress => WindSealStage::SCRIPT_DOMAIN,
        LightSealProgress => LightSealStage::SCRIPT_DOMAIN,
        BoltzmansBookRouteA => BoltzmanTowerKeyStage::SCRIPT_DOMAIN,
        BoltzmansBookRouteB => PietroInfiltrationStage::SCRIPT_DOMAIN,
        AsgardRanchFirstPartRouteA => AsgardRanchEarlyRouteStage::SCRIPT_DOMAIN,
        AsgardRanchFirstPartRouteB => AsgardRanchLaterRouteStage::SCRIPT_DOMAIN,
        AsgardRanch => AsgardRanchStage::SCRIPT_DOMAIN,
        BookOfRegeneration => BookOfRegenerationStage::SCRIPT_DOMAIN,
        CelsiusPactRoute => CelsiusPactStage::SCRIPT_DOMAIN,
        GnomePactRoute => GnomePactStage::SCRIPT_DOMAIN,
        ShadowPactRoute => ShadowPactStage::SCRIPT_DOMAIN,
        LuinRebuilding => LuinRebuildingStage::SCRIPT_DOMAIN,
        FlanoirCompanion => CharacterId::SCRIPT_DOMAIN,
        KateRescueRoute => KateRescueStage::SCRIPT_DOMAIN,
        ManaLeafHerbRoute => ManaLeafHerbStage::SCRIPT_DOMAIN,
        LinkiteTree => LinkiteTreeStage::SCRIPT_DOMAIN,
        SideEvent => SideEventState::SCRIPT_DOMAIN,
        _ => return None,
    };
    Some((
        i32::from(crate::scenario::known_global_address(word)),
        domain,
    ))
}
