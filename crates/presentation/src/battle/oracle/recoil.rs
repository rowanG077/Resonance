//! Compare a single grounded travel recoil in the independently observed shot basis.
//! Unsupported or unproved inputs retain ordinary world-position comparison.
use super::{Observation, Trace, Witness, compare::axes, projectile_random, reaction::STUN_BANK};
use anyhow::{Context as ContextExt, Result};
use resonance_content::requirements;
use resonance_content::{
    battle_action::ActionHit,
    battle_projectile::{Contact, RecoilDirection},
};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct QualifiedRecoil {
    actor: u64,
    first: usize,
    origins: [[f64; 3]; 2],
    bases: [[f64; 2]; 2],
}

impl QualifiedRecoil {
    /// Changes only the two already proved planar coordinates of this recipient.
    pub(super) fn canonicalize(&self, side: usize, frame: usize, actor: &mut Value) {
        if frame < self.first || actor["actor"] != self.actor {
            return;
        }
        if let Ok(position) = actor.vector("position") {
            let [along, across] = project(position, self.origins[side], self.bases[side]);
            actor["position"] = json!([along, position[1], across]);
        }
    }
}

fn travel_recoil(contact: &Contact, hit: &ActionHit) -> bool {
    contact.hit == RecoilDirection::Travel
        && !contact.survives_contact
        && hit.recoil_delay == 0
        && !hit.suppress_reaction
        && !hit.alternate_motion
        && !hit.knock_down
        && !hit.launch
}

/// The caller retains ordinary world coordinates if any proof fails.
pub(super) fn validate(
    source: &Trace,
    native: &Trace,
    projectiles: &projectile_random::Validated,
) -> Result<QualifiedRecoil> {
    let source_hit = source
        .events_of("hit")
        .witness("missing unique source hit")?;
    let native_hit = native
        .events_of("hit")
        .witness("missing unique native hit")?;
    let id = source_hit.uint("projectile")?;
    let target = source_hit.uint("target")?;
    requirements! {
        "travel recoil requires identical noncritical single contacts" =>
            source.frames.len()==native.frames.len(),
            source_hit.agrees(native_hit,&["owner","target","projectile","action","clock","presentation_clock"]),
            source_hit["critical"] == false, native_hit["critical"] == false;
        "unqualified projectile or controlled recipient" =>
            projectiles.ids.contains(&id),!projectiles.ricochets.contains(&id),
            !source.setup["recipient_input"].is_object();
        "recoil evidence differs" =>
            source.setup.agrees(&native.setup,&["catalogue","reaction_recoil","reaction_recoil_module"]);
    }
    let launch = select!(source.setup.rows("projectile_launches")?, projectile = id)
        .witness("missing unique recoil launch")?;
    let authored: projectile_random::AuthoredAction = launch.read("authored_action")?;
    authored.verify_catalogue(source)?;
    let (definition, hit) = authored.emission()?;
    let evidence = super::content_evidence::Evidence::parse(&source.setup["reaction_recoil"])?;
    let module: super::random_inputs::Pin = source.setup.read("reaction_recoil_module")?;
    module.read_bytes()?;
    let recoil = evidence.recoil()?;
    let &[amount, vertical] = recoil
        .impulses
        .get(usize::from(hit.recoil))
        .context("missing recoil impulse")?;
    let stun = native.setup.rows("contact_stun")?;
    requirements! {
        "unproved grounded travel recoil" =>
            travel_recoil(&definition.contact,&hit), module.sha256==evidence.source_digest()?,
            amount.is_finite(), amount>0., vertical==0.;
        "unproved unstunned contact" =>
            select!(stun,target,clock=source_hit["clock"],stunned=false).next().is_some(),
            select!(stun,target).all(|entry|entry["stunned"]==false);
    }
    let amount = f64::from(amount);
    let clock = source_hit.uint("presentation_clock")?;
    let contact = source.presentation_frame(clock)?;
    let first = contact + 1;
    requirements!("recoil interval differs" =>
        first<source.frames.len(),native.presentation_frame(clock)?==contact
    );
    let grounded = |frame: &Value| -> Result<_> {
        let p = frame
            .actor(target)
            .context("missing recoil recipient")?
            .vector("position")?;
        requirements!("recipient left ground" => p[1]==0.);
        Ok(p)
    };
    let mut result = QualifiedRecoil {
        actor: target,
        first,
        ..Default::default()
    };
    let mut residuals = [[0.; 2]; 2];
    for (side, trace) in [source, native].into_iter().enumerate() {
        for event in select!(
            trace.events,
            kind = "declaration_started",
            owner = target,
            bank = STUN_BANK
        ) {
            requirements!("unexpected stun declaration" =>
                event["member"] != super::content_evidence::template_member(trace,STUN_BANK,19)?
            );
        }
        let frame = &trace.frames[contact];
        let [x, _, z] = frame
            .shot(id)
            .context("unobserved contact velocity")?
            .vector("velocity")?;
        let length = x.hypot(z);
        requirements!("unresolved recoil direction" => length>0.01);
        let basis = [x / length, z / length];
        let before = grounded(frame)?;
        let origin = grounded(&trace.frames[first])?;
        result.bases[side] = basis;
        result.origins[side] = origin;
        residuals[side] = [
            origin[0] - before[0] - amount * basis[0],
            origin[2] - before[2] - amount * basis[1],
        ];
    }
    axes(residuals[0], residuals[1], "recoil entry residual")?;
    for index in first..source.frames.len() {
        let local = |trace: &Trace, side: usize| -> Result<_> {
            Ok(project(
                grounded(&trace.frames[index])?,
                result.origins[side],
                result.bases[side],
            ))
        };
        axes(local(source, 0)?, local(native, 1)?, "recoil trajectory")?;
    }
    Ok(result)
}

fn project(position: [f64; 3], origin: [f64; 3], basis: [f64; 2]) -> [f64; 2] {
    let (x, z) = (position[0] - origin[0], position[2] - origin[2]);
    [x * basis[0] + z * basis[1], -x * basis[1] + z * basis[0]]
}

#[test]
fn travel_recoil_accepts_omitted_defaults_but_rejects_delays_and_persistent_shots() {
    let mut contact: Contact = serde_json::from_value(json!({
        "recoil_direction":"travel","shape":{"kind":"box"},"radius":1,"height":1
    }))
    .unwrap();
    let mut hit: ActionHit =
        serde_json::from_value(json!({"kind":"slash","power":"normal"})).unwrap();
    assert!(travel_recoil(&contact, &hit));
    hit.recoil_delay = 1;
    assert!(!travel_recoil(&contact, &hit));
    hit.recoil_delay = 0;
    contact.survives_contact = true;
    assert!(!travel_recoil(&contact, &hit));
}
