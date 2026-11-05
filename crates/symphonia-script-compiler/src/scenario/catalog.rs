use crate::{Diagnostic, ScriptKind, SourceResolver, syntax};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};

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

    pub fn from_sources(sources: &impl SourceResolver) -> Result<Self, Diagnostic> {
        Self::from_resolver(|module| sources.source(module))
    }

    /// Borrow the standard modules directly from an archive or a set of files.
    pub fn from_resolver<'a>(
        mut resolve: impl FnMut(&str) -> Option<&'a str>,
    ) -> Result<Self, Diagnostic> {
        let mut result = Self::default();
        for module in [
            "story",
            "characters",
            "monsters",
            "items",
            "fields",
            "music",
            "battle",
            "locations",
            "world",
            "effects",
            "treasure",
            "figurines",
            "scenario",
            "techniques",
            "recipes",
            "resources",
            "skits",
        ] {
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
                    return Err(enumeration.at.error("duplicate constant enum"));
                };
                let members = entry.insert(BTreeMap::new());
                let mut next = 0i64;
                for (name, payload, discriminant) in enumeration.variants {
                    if !payload.is_empty() {
                        continue;
                    }
                    let value = match discriminant {
                        Some(value) => number(&value)
                            .ok_or_else(|| enumeration.at.error("invalid enum discriminant"))?,
                        None => next,
                    };
                    let value = i32::try_from(value)
                        .map_err(|_| enumeration.at.error("scenario constants must fit i32"))?;
                    let symbol: Arc<str> = format!("{domain}::{name}").into();
                    if result.symbols.insert(symbol.clone(), value).is_some() {
                        return Err(enumeration.at.error("duplicate enum variant"));
                    }
                    if members.insert(value, symbol).is_some() {
                        return Err(enumeration.at.error("duplicate enum discriminant"));
                    }
                    if domain == "story::GlobalId"
                        && let Some((address, domain)) = global_domain(value)
                    {
                        result.global_domains.insert(address, domain);
                    }
                    next = i64::from(value) + 1;
                }
            }
        }
        Ok(result)
    }

    pub(super) fn require(&self, domain: &str) -> Result<(), Diagnostic> {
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

    // Only a declared member of the exact four-digit scene enum gives a
    // scalar a scene-specific name. Equal values in other enums are unrelated.
    fn field_domain(
        &self,
        context: super::Context,
        module: &str,
        suffix: &str,
        value: i32,
    ) -> Option<&str> {
        let super::Context::FieldScene(field) = context else {
            return None;
        };
        if field > 9999 {
            return None;
        }
        let (domain, members) = self
            .domains
            .get_key_value(&format!("{module}::Field{field:04}{suffix}"))?;
        members.contains_key(&value).then_some(domain)
    }

    pub(super) fn scoped_flag_domain(&self, context: super::Context, value: i32) -> Option<&str> {
        if context == super::Context::World {
            self.name("story::WorldFlag", value)
                .map(|_| "story::WorldFlag")
        } else {
            self.field_domain(context, "story", "Flag", value)
        }
    }

    pub(super) fn scoped_flag_base_domain(
        &self,
        context: super::Context,
        value: i32,
    ) -> Option<&str> {
        self.field_domain(context, "story", "FlagBase", value)
    }

    pub(super) fn scoped_model_domain(&self, context: super::Context, value: i32) -> Option<&str> {
        self.field_domain(context, "resources", "ModelId", value)
    }

    pub(super) fn scoped_value_domain<'a>(
        &'a self,
        domain: Option<&'a str>,
        context: super::Context,
        value: Option<i32>,
    ) -> Option<&'a str> {
        if domain == Some("story::StoryStage")
            && let Some(scoped) =
                value.and_then(|n| self.field_domain(context, "story", "StoryStage", n))
        {
            return Some(scoped);
        }
        domain
    }

    pub(super) fn scoped_comparison_domain<'a>(
        &'a self,
        domain: Option<&'a str>,
        context: super::Context,
        value: Option<i32>,
        allow_bound_before: bool,
    ) -> Option<&'a str> {
        let exact = self.scoped_value_domain(domain, context, value)?;
        if allow_bound_before
            && let Some(value) = value
            && self.name(exact, value).is_none()
            && let Some(anchor) = value.checked_add(1)
            && let Some(scoped) = self.scoped_value_domain(domain, context, Some(anchor))
            && self.bound_before(scoped, value).is_some()
        {
            return Some(scoped);
        }
        Some(exact)
    }

    pub(super) fn bound_before(&self, domain: &str, value: i32) -> Option<String> {
        if !domain.starts_with("story::") || !domain.ends_with("Stage") {
            return None;
        }
        let anchor = self.name(domain, value.checked_add(1)?)?;
        Some(format!("bound_before({anchor})"))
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
        if allow_bound_before && let Some(bound) = self.bound_before(domain, value) {
            return Some((bound, Spelling::Symbolic));
        }
        if domain == "resources::VoiceArchiveReference" {
            let base = value & !0xffff;
            return self.name(domain, base).map(|name| {
                (
                    format!("voice_archive({name}, {})", value as u32 & 0xffff),
                    Spelling::Symbolic,
                )
            });
        }
        if !matches!(domain, "scenario::DialogueFlag" | "scenario::AnimationFlag") || value < 0 {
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

pub(super) fn number(source: &str) -> Option<i64> {
    let source = source.replace('_', "");
    let (negative, source) = source
        .strip_prefix('-')
        .map_or((false, source.as_str()), |s| (true, s));
    let n = if let Some(hex) = source
        .strip_prefix("0x")
        .or_else(|| source.strip_prefix("0X"))
    {
        i64::from_str_radix(hex, 16).ok()?
    } else {
        source.parse().ok()?
    };
    if negative { n.checked_neg() } else { Some(n) }
}

/// Bind quest words once for all scripts and messages using these definitions.
/// New counters remain ordinary scalars until their meaning has been reviewed.
fn global_domain(index: i32) -> Option<(i32, &'static str)> {
    use symphonia_constants::GlobalId::{self, *};
    let word = GlobalId::try_from(index).ok()?;
    let domain = match word {
        Story => "story::StoryStage",
        ColetteAngelProgress => "story::ColetteAngelStage",
        WorldMusicBank => "world::MusicBankId",
        PalmacostaRanchAssaultRoute => "story::PalmacostaRanchAssaultStage",
        PalmacostaRanchDorrRoute => "story::PalmacostaRanchDorrStage",
        FireSealProgress => "story::FireSealStage",
        WaterSealProgress => "story::WaterSealStage",
        WindSealProgress => "story::WindSealStage",
        LightSealProgress => "story::LightSealStage",
        BoltzmansBookRouteA => "story::BoltzmanTowerKeyStage",
        BoltzmansBookRouteB => "story::PietroInfiltrationStage",
        AsgardRanchFirstPartRouteA => "story::AsgardRanchEarlyRouteStage",
        AsgardRanchFirstPartRouteB => "story::AsgardRanchLaterRouteStage",
        AsgardRanch => "story::AsgardRanchStage",
        BookOfRegeneration => "story::BookOfRegenerationStage",
        CelsiusPactRoute => "story::CelsiusPactStage",
        GnomePactRoute => "story::GnomePactStage",
        ShadowPactRoute => "story::ShadowPactStage",
        LuinRebuilding => "story::LuinRebuildingStage",
        FlanoirCompanion => "characters::CharacterId",
        KateRescueRoute => "story::KateRescueStage",
        ManaLeafHerbRoute => "story::ManaLeafHerbStage",
        LinkiteTree => "story::LinkiteTreeStage",
        SideEvent => "story::SideEventState",
        _ => return None,
    };
    Some((
        i32::from(symphonia_script::scenario::known_global_address(word)),
        domain,
    ))
}
