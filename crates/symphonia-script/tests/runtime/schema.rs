use serde::{Deserialize, Serialize};
use serde_json::{Value, from_value, json, to_value};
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
    Fixed { value: u16 },
}

#[derive(Debug, PartialEq, Serialize, Deserialize, AssetSchema)]
struct Entry {
    #[serde(default)]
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
    Current {
        target: Link,
        ready: bool,
    },
    #[serde(untagged)]
    ImplicitReady {
        target: String,
        #[serde(default)]
        ready: bool,
    },
    #[serde(untagged)]
    Raw(BTreeMap<String, Link>),
    #[serde(untagged)]
    Flagged(BTreeMap<String, (Link, bool)>),
    #[serde(untagged)]
    Named(BTreeMap<String, (String, Link)>),
}

#[track_caller]
fn export<T: symphonia_script::schema::AssetSchema>(g: &mut Graph, name: &str) -> TypeId {
    let ty = g.register::<T>();
    g.export(&format!("assets::{name}"), ty).unwrap();
    ty
}

fn canonical<T: serde::de::DeserializeOwned + Serialize>(input: &Value) -> Value {
    to_value(from_value::<T>(input.clone()).unwrap()).unwrap()
}

#[track_caller]
fn links(g: &Graph, root: TypeId, input: Value, expected: &[(&str, &str)]) {
    let wire = canonical::<MixedReferences>(&input);
    let checked = g.checked().unwrap();
    let (normalized, mut found) = checked.normalize_with_references(root, input, 0).unwrap();
    assert_eq!(normalized, wire);
    found.sort_by(|a, b| a.2.cmp(&b.2));
    let expected: Vec<_> = expected
        .iter()
        .map(|&(key, path)| ("link".into(), key.into(), path.into()))
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn rust_wire_graph_keeps_recursive_constructors_defaults_and_exact_map_values() {
    let mut graph = Graph::default();
    let document = export::<Document>(&mut graph, "Document");
    let entry = export::<Entry>(&mut graph, "Entry");
    let input = json!({
        "values":{"7":9007199254740993_u64},
        "flags":{"false":"disabled","true":"enabled"},
        "events":[{"branch":[{"pose":{}}]}]
    });
    let expected: Document = from_value(input.clone()).unwrap();
    let checked = graph.checked().unwrap();
    let normalized = checked.normalize(document, input.clone()).unwrap();
    assert_eq!(normalized, graph.normalize(document, input).unwrap());
    assert_eq!(
        from_value::<Document>(normalized.clone()).unwrap(),
        expected
    );
    assert_eq!(normalized["values"]["7"].as_u64(), Some(9007199254740993));
    assert_eq!(normalized["events"][0]["branch"][0]["at"], 0);
    assert_eq!(normalized["events"][0]["branch"][0]["pose"]["rate"], 1.0);
    // Explicit wire, typed event and projected fields must agree. Each
    // external constructor inherits the defaulted time from Entry.
    let construct = |name: &str, input: Value, event: Event, wire: Value, projected: Value| {
        let ty = graph.exports()[&format!("assets::Entry::{name}")];
        assert_eq!(graph.construct(ty, input).unwrap(), wire, "{name}");
        let at = from_value(wire["at"].clone()).unwrap();
        let expected = Entry { at, event };
        assert_eq!(
            from_value::<Entry>(wire.clone()).unwrap(),
            expected,
            "{name}"
        );
        assert_eq!(to_value(expected).unwrap(), wire, "{name}");
        assert_eq!(graph.project(ty, &wire).unwrap(), projected, "{name}");
        ty
    };
    let pose = construct(
        "Pose",
        json!({"rate":2.5}),
        Event::Pose { rate: 2.5 },
        json!({"at":0,"pose":{"rate":2.5}}),
        json!({"at":0,"rate":2.5}),
    );
    assert!(graph.field(pose, "at").is_some());
    assert!(graph.field(pose, "rate").is_some());
    let wire = json!({"at":3,"branch":[{"at":0,"pose":{"rate":3.5}}]});
    let child = Entry {
        at: 0,
        event: Event::Pose { rate: 3.5 },
    };
    let branch = construct(
        "Branch",
        json!({"at":3,"branch":[{"pose":{"rate":3.5}}]}),
        Event::Branch(vec![child]),
        wire.clone(),
        wire,
    );
    let fixed = construct(
        "Nested::Fixed",
        json!({"value":9}),
        Event::Nested {
            choice: Choice::Fixed { value: 9 },
        },
        json!({"at":0,"nested":{"kind":"fixed","value":9}}),
        json!({"at":0,"value":9}),
    );
    assert!(graph.assignable(entry, fixed));
    let payload = graph.exports()["assets::schema::recording::Recorded"];
    let recorded = construct(
        "Recorded",
        json!({"rate":2.0}),
        Event::Recorded(recording::Recorded { rate: 2.0 }),
        json!({"at":0,"recorded":{"rate":2.0}}),
        json!({"at":0,"rate":2.0}),
    );
    let branch_type = graph.field(branch, "branch").unwrap().ty;
    let entries = graph.register::<Vec<Entry>>();
    assert!(graph.assignable(entries, branch_type));
    assert_eq!(graph.element(branch_type), Some(entry));
    assert_ne!(recorded, payload);
    assert_eq!(
        graph.construct(payload, json!({"rate":3.0})).unwrap(),
        json!({"rate":3.0})
    );
    for input in [
        json!({"pose": {}}),
        json!({"nested": {"kind":"fixed","value":7}}),
    ] {
        assert_eq!(
            canonical::<Entry>(&input),
            graph.normalize(entry, input).unwrap()
        );
    }
    let malformed = |input| graph.normalize(entry, input).unwrap_err();
    malformed(json!({"at":3,"time":4,"pose":{}}));
    assert!(malformed(json!({"pose":{"raet":1}})).contains("raet"));
    let nonzero = graph.register::<std::num::NonZeroU16>();
    assert!(graph.normalize(nonzero, json!(0)).is_err());
    assert_eq!(graph.normalize(nonzero, json!(7)).unwrap(), json!(7));
    let optional_array = graph.register::<Option<Vec<Entry>>>();
    assert_eq!(graph.array_hint(optional_array, 2), Some(entries));
    let key_type = |name| {
        graph
            .map_key(graph.field(document, name).unwrap().ty)
            .unwrap()
    };
    let keys = key_type("values");
    assert_eq!(graph.decode_key(keys, "7").unwrap(), json!(7));
    assert!(graph.decode_key(keys, "07").is_err());
    assert!(graph.decode_key(keys, "4294967296").is_err());
    let flags = key_type("flags");
    assert_eq!(graph.decode_key(flags, "true").unwrap(), json!(true));
    assert!(graph.decode_key(flags, "1").is_err());

    let mixed = export::<Mixed>(&mut graph, "Mixed");
    for (input, variant) in [
        (json!("unit"), 0),
        (json!({"tagged":{"value":9}}), 1),
        (json!(7), 2),
        (json!(256), 3),
        (json!([2, 3]), 4),
        // A malformed tagged payload can still be a valid raw fallback payload.
        (json!({"tagged":4}), 5),
    ] {
        let expected = canonical::<Mixed>(&input);
        let wire = graph.normalize(mixed, input).unwrap();
        assert_eq!(wire, expected);
        assert_eq!(graph.deconstruct(mixed, &wire).unwrap().0, variant);
    }
    let values = graph.exports()["assets::Mixed::Values"];
    let wire = graph.construct(values, json!([4, 5])).unwrap();
    assert_eq!(wire, json!([4, 5]));
    assert_eq!(graph.project(values, &wire).unwrap(), json!([4, 5]));
    assert!(graph.assignable(mixed, values));
    let array = graph.register::<Vec<u16>>();
    assert_eq!(graph.array_hint(mixed, 2), Some(array));
    assert!(graph.assignable(mixed, array));
    for input in [
        json!({"values":[4, 5]}),
        json!({"tagged":{"value":65536}}),
        json!(-1),
    ] {
        assert!(from_value::<Mixed>(input.clone()).is_err());
        assert!(graph.normalize(mixed, input).is_err());
    }
    let adjacent = export::<Adjacent>(&mut graph, "Adjacent");
    let values = graph.exports()["assets::Adjacent::Values"];
    assert_eq!(graph.construct(values, json!([6])).unwrap(), json!([6]));
    for input in [json!({"kind":"tagged","payload":7}), json!([6])] {
        assert_eq!(
            canonical::<Adjacent>(&input),
            graph.normalize(adjacent, input).unwrap()
        );
    }
    let tagged_fallback = json!({"kind":"values","payload":[6]});
    assert!(from_value::<Adjacent>(tagged_fallback.clone()).is_err());
    assert!(graph.normalize(adjacent, tagged_fallback).is_err());
    let references = export::<MixedReferences>(&mut graph, "MixedReferences");
    let input = json!({"tagged":"targets/one","other":"targets/two"});
    let expected = canonical::<MixedReferences>(&input);
    let wire = graph.normalize(references, input).unwrap();
    assert_eq!(wire, expected);
    // The constructor and its parent describe the same wire document.
    for root in [references, graph.exports()["assets::MixedReferences::Raw"]] {
        links(
            &graph,
            root,
            wire.clone(),
            &[
                ("targets/two", r#"$["other"]"#),
                ("targets/one", r#"$["tagged"]"#),
            ],
        );
    }
    // Both Pair and Flagged read a link before their second element fails.
    links(
        &graph,
        references,
        json!({"pair":["rejected", "selected"]}),
        &[("selected", r#"$["pair"][1]"#)],
    );
    // The defaulted flag selects Current when the saved wire is loaded again.
    let target = json!({"target":"selected"});
    assert_eq!(
        canonical::<MixedReferences>(&target),
        json!({"target":"selected", "ready":false})
    );
    links(
        &graph,
        references,
        target,
        &[("selected", r#"$["target"]"#)],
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
