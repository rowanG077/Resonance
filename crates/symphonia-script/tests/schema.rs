use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use symphonia_script::{
    AssetSchema,
    schema::{Graph, Shape, TypeId},
};

fn rate() -> f64 {
    1.0
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
#[serde(rename_all = "snake_case")]
enum Event {
    #[serde(alias = "standing")]
    Pose {
        #[serde(default = "rate")]
        rate: f64,
    },
    Branch(Vec<Entry>),
    Nested {
        #[serde(flatten)]
        choice: Choice,
    },
    Recorded(recording::Recorded),
}

mod recording {
    use super::*;
    #[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
    pub struct Recorded {
        pub rate: f64,
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Choice {
    #[serde(alias = "constant")]
    Fixed {
        #[serde(alias = "amount")]
        value: u16,
    },
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
struct Entry {
    #[serde(default, alias = "time")]
    at: u16,
    #[serde(flatten)]
    event: Event,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
struct Document {
    values: BTreeMap<u32, u64>,
    flags: BTreeMap<bool, String>,
    events: Vec<Entry>,
    optional: Option<String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
#[serde(rename_all = "snake_case")]
enum Mixed {
    Unit,
    Tagged {
        value: u16,
    },
    #[serde(untagged)]
    Small(u8),
    #[serde(untagged)]
    Wide(u16),
    #[serde(untagged)]
    Values(Vec<u16>),
    #[serde(untagged)]
    Fields(BTreeMap<String, u16>),
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
enum Adjacent {
    Tagged(u16),
    #[serde(untagged)]
    Values(Vec<u16>),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Link(String);
impl symphonia_script::schema::AssetSchema for Link {
    fn register(graph: &mut Graph) -> TypeId {
        graph.declare::<Self>(|_| Shape::Reference {
            family: "link".into(),
        })
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
#[serde(rename_all = "snake_case")]
enum MixedReferences {
    Tagged(Link),
    Pair(Link, u8),
    #[serde(untagged)]
    Raw(BTreeMap<String, Link>),
    #[serde(untagged)]
    Flagged(BTreeMap<String, (Link, bool)>),
    #[serde(untagged)]
    Named(BTreeMap<String, (String, Link)>),
    #[serde(untagged)]
    Current {
        target: Link,
        ready: bool,
    },
    #[serde(untagged)]
    Legacy {
        #[serde(alias = "old")]
        target: String,
        ready: bool,
    },
}

#[test]
fn rust_wire_graph_keeps_recursive_constructors_defaults_and_exact_map_values() {
    let mut graph = Graph::default();
    let document = graph.register::<Document>();
    let entry = graph.register::<Entry>();
    graph.export("assets::Document", document).unwrap();
    graph.export("assets::Entry", entry).unwrap();
    let input = json!({
        "values":{"7":9007199254740993_u64},
        "flags":{"false":"disabled","true":"enabled"},
        "events":[{"branch":[{"pose":{}}]}]
    });
    let expected: Document = serde_json::from_value(input.clone()).unwrap();
    let normalized = graph
        .checked()
        .unwrap()
        .normalize(document, input.clone())
        .unwrap();
    assert_eq!(normalized, graph.normalize(document, input).unwrap());
    assert_eq!(
        serde_json::from_value::<Document>(normalized.clone()).unwrap(),
        expected
    );
    assert_eq!(normalized["values"]["7"].as_u64(), Some(9007199254740993));
    assert_eq!(normalized["events"][0]["branch"][0]["at"], 0);
    assert_eq!(normalized["events"][0]["branch"][0]["pose"]["rate"], 1.0);
    let pose = graph.exports()["assets::Entry::Pose"];
    let wire = graph.construct(pose, json!({"rate":2.5})).unwrap();
    assert_eq!(wire, json!({"at":0,"pose":{"rate":2.5}}));
    assert_eq!(
        serde_json::from_value::<Entry>(wire.clone()).unwrap(),
        Entry {
            at: 0,
            event: Event::Pose { rate: 2.5 }
        }
    );
    assert_eq!(
        graph.project(pose, &wire).unwrap(),
        json!({"at":0,"rate":2.5})
    );
    assert!(graph.field(pose, "at").is_some());
    assert!(graph.field(pose, "rate").is_some());
    let branch = graph.exports()["assets::Entry::Branch"];
    let branch_wire = graph
        .construct(branch, json!({"at":3,"branch":[{"pose":{"rate":3.5}}]}))
        .unwrap();
    let branch_value = Entry {
        at: 3,
        event: Event::Branch(vec![Entry {
            at: 0,
            event: Event::Pose { rate: 3.5 },
        }]),
    };
    assert_eq!(
        serde_json::from_value::<Entry>(branch_wire.clone()).unwrap(),
        branch_value
    );
    assert_eq!(serde_json::to_value(&branch_value).unwrap(), branch_wire);
    assert_eq!(
        graph.project(branch, &branch_wire).unwrap(),
        json!({"at":3,"branch":[{"at":0,"pose":{"rate":3.5}}]})
    );
    let branch_type = graph.field(branch, "branch").unwrap().ty;
    let entries = graph.register::<Vec<Entry>>();
    assert!(graph.assignable(entries, branch_type));
    assert_eq!(graph.element(branch_type), Some(entry));
    let fixed = graph.exports()["assets::Entry::Nested::Fixed"];
    let fixed_wire = graph.construct(fixed, json!({"value":9})).unwrap();
    assert_eq!(
        fixed_wire,
        json!({"at":0,"nested":{"kind":"fixed","value":9}})
    );
    assert_eq!(
        graph.project(fixed, &fixed_wire).unwrap(),
        json!({"at":0,"value":9})
    );
    assert!(graph.assignable(entry, fixed));
    let recorded = graph.exports()["assets::Entry::Recorded"];
    let payload = graph.exports()["assets::recording::Recorded"];
    assert_ne!(recorded, payload);
    let recorded_wire = graph.construct(recorded, json!({"rate":2.0})).unwrap();
    assert_eq!(recorded_wire, json!({"at":0,"recorded":{"rate":2.0}}));
    assert_eq!(
        serde_json::from_value::<Entry>(recorded_wire).unwrap(),
        Entry {
            at: 0,
            event: Event::Recorded(recording::Recorded { rate: 2.0 })
        }
    );
    assert_eq!(
        graph.construct(payload, json!({"rate":3.0})).unwrap(),
        json!({"rate":3.0})
    );
    for input in [
        json!({"standing": {}}),
        json!({"nested": {"kind":"constant","amount":7}}),
    ] {
        let expected: Entry = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(
            graph.normalize(entry, input).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }
    let aliased = json!({"time":4,"nested":{"kind":"constant","value":7}});
    assert_eq!(
        graph.normalize(entry, aliased.clone()).unwrap(),
        serde_json::to_value(serde_json::from_value::<Entry>(aliased).unwrap()).unwrap()
    );
    assert!(
        graph
            .normalize(entry, json!({"at":3,"time":4,"pose":{}}))
            .is_err()
    );
    assert!(
        graph
            .normalize(entry, json!({"pose":{"raet":1}}))
            .unwrap_err()
            .contains("raet")
    );
    let nonzero = graph.register::<std::num::NonZeroU16>();
    assert!(graph.normalize(nonzero, json!(0)).is_err());
    assert_eq!(graph.normalize(nonzero, json!(7)).unwrap(), json!(7));
    let optional_array = graph.register::<Option<Vec<Entry>>>();
    assert_eq!(
        graph.array_hint(optional_array, 2),
        Some(graph.register::<Vec<Entry>>())
    );
    let keys = graph
        .map_key(graph.field(document, "values").unwrap().ty)
        .unwrap();
    assert_eq!(graph.decode_key(keys, "7").unwrap(), json!(7));
    assert!(graph.decode_key(keys, "07").is_err());
    assert!(graph.decode_key(keys, "4294967296").is_err());
    let flags = graph
        .map_key(graph.field(document, "flags").unwrap().ty)
        .unwrap();
    assert_eq!(graph.decode_key(flags, "true").unwrap(), json!(true));
    assert!(graph.decode_key(flags, "1").is_err());

    let mixed = graph.register::<Mixed>();
    graph.export("assets::Mixed", mixed).unwrap();
    for (input, variant) in [
        (json!("unit"), 0),
        (json!({"tagged":{"value":9}}), 1),
        (json!(7), 2),
        (json!(256), 3),
        (json!([2, 3]), 4),
        // A malformed tagged payload can still be a valid raw fallback payload.
        (json!({"tagged":4}), 5),
    ] {
        let expected: Mixed = serde_json::from_value(input.clone()).unwrap();
        let wire = graph.normalize(mixed, input).unwrap();
        assert_eq!(wire, serde_json::to_value(&expected).unwrap());
        assert_eq!(graph.deconstruct(mixed, &wire).unwrap().0, variant);
    }
    let values = graph.exports()["assets::Mixed::Values"];
    let wire = graph.construct(values, json!([4, 5])).unwrap();
    assert_eq!(wire, json!([4, 5]));
    assert_eq!(graph.project(values, &wire).unwrap(), json!([4, 5]));
    assert!(graph.assignable(mixed, values));
    assert_eq!(
        graph.array_hint(mixed, 2),
        Some(graph.register::<Vec<u16>>())
    );
    for input in [
        json!({"values":[4, 5]}),
        json!({"tagged":{"value":65536}}),
        json!(-1),
    ] {
        assert!(serde_json::from_value::<Mixed>(input.clone()).is_err());
        assert!(graph.normalize(mixed, input).is_err());
    }
    let adjacent = graph.register::<Adjacent>();
    graph.export("assets::Adjacent", adjacent).unwrap();
    let values = graph.exports()["assets::Adjacent::Values"];
    assert_eq!(graph.construct(values, json!([6])).unwrap(), json!([6]));
    for input in [json!({"kind":"tagged","payload":7}), json!([6])] {
        let expected: Adjacent = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(
            graph.normalize(adjacent, input).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }
    let tagged_fallback = json!({"kind":"values","payload":[6]});
    assert!(serde_json::from_value::<Adjacent>(tagged_fallback.clone()).is_err());
    assert!(graph.normalize(adjacent, tagged_fallback).is_err());
    let references = graph.register::<MixedReferences>();
    graph.export("assets::MixedReferences", references).unwrap();
    let input = json!({"tagged":"targets/one","other":"targets/two"});
    let expected: MixedReferences = serde_json::from_value(input.clone()).unwrap();
    let wire = graph.normalize(references, input).unwrap();
    assert_eq!(wire, serde_json::to_value(expected).unwrap());
    // The constructor and its parent describe the same wire document.
    for root in [references, graph.exports()["assets::MixedReferences::Raw"]] {
        let (normalized, mut found) = graph
            .checked()
            .unwrap()
            .normalize_with_references(root, wire.clone(), 0)
            .unwrap();
        assert_eq!(normalized, wire);
        found.sort_by(|a, b| a.2.cmp(&b.2));
        assert_eq!(
            found,
            [
                ("link".into(), "targets/two".into(), "$[\"other\"]".into()),
                ("link".into(), "targets/one".into(), "$[\"tagged\"]".into()),
            ]
        );
    }
    // Both Pair and Flagged read a link before their second element fails.
    let input = json!({"pair":["rejected", "selected"]});
    let expected: MixedReferences = serde_json::from_value(input.clone()).unwrap();
    let (wire, found) = graph
        .checked()
        .unwrap()
        .normalize_with_references(references, input, 0)
        .unwrap();
    assert_eq!(wire, serde_json::to_value(expected).unwrap());
    assert_eq!(
        found,
        [("link".into(), "selected".into(), "$[\"pair\"][1]".into())]
    );
    // The canonical key selects Current when the saved wire is loaded again.
    let (wire, found) = graph
        .checked()
        .unwrap()
        .normalize_with_references(references, json!({"old":"legacy", "ready":true}), 0)
        .unwrap();
    assert_eq!(wire, json!({"target":"legacy", "ready":true}));
    assert_eq!(
        found,
        [("link".into(), "legacy".into(), "$[\"target\"]".into())]
    );
    graph.check().unwrap();
    let unfinished = graph.reserve("unfinished");
    let error = graph.checked().err().unwrap();
    assert_eq!(error, "incomplete type unfinished");
    assert_eq!(graph.normalize(document, normalized).unwrap_err(), error);
    graph.define(unfinished, Shape::Alias(document));
    graph.check().unwrap();
    let original = graph.clone();
    graph.set_export("broken".into(), TypeId(usize::MAX));
    assert_eq!(graph.check().unwrap_err(), "invalid exported type");
    original.check().unwrap();
    graph.set_export("broken".into(), document);
    graph.check().unwrap();
    graph.serialized_default(Err("unrepresentable"));
    assert_eq!(
        graph.check().unwrap_err(),
        "Rust default cannot be serialized: unrepresentable"
    );
}
