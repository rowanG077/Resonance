//! Ordinary strings, with named inline controls only where they are needed.
use super::{Expression, Message, Token};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error, ser::SerializeMap};
use serde_json::Value;
use symphonia_constants::{ActorSelector, CharacterId, MessageControl, VoiceControl};

#[derive(Deserialize, crate::AssetSchema)]
#[serde(untagged)]
enum Document {
    Text(String),
    Parts(Vec<Token>),
}
impl crate::schema::AssetSchema for Message {
    fn register(graph: &mut crate::schema::Graph) -> crate::schema::TypeId {
        graph.declare::<Self>(|graph| crate::schema::Shape::Alias(graph.register::<Document>()))
    }
}

const CONTROLS: &[(u8, &str)] = &[
    (MessageControl::CharacterName.raw(), "actor_name"),
    (MessageControl::Delay.raw(), "delay"),
    (MessageControl::Color.raw(), "color"),
    (MessageControl::ItemName.raw(), "item_name"),
    (MessageControl::Number.raw(), "number"),
    (MessageControl::Evaluate.raw(), "evaluate"),
    (MessageControl::Control7.raw(), "unidentified_control_7"),
    (MessageControl::NumberInput.raw(), "number_input"),
    (MessageControl::Voice.raw(), "voice"),
    (MessageControl::TitleName.raw(), "title_name"),
    (MessageControl::TechniqueName.raw(), "technique_name"),
];

fn labels(opcode: u8) -> &'static [(i32, &'static str)] {
    static ACTORS: std::sync::LazyLock<Vec<(i32, &str)>> = std::sync::LazyLock::new(|| {
        std::iter::once((ActorSelector::Controlled.raw(), "controlled"))
            .chain(
                CharacterId::ALL
                    .iter()
                    .filter_map(|id| Some((i32::from(id.raw()), id.resource_name()?))),
            )
            .collect()
    });
    const VOICE_LABELS: &[(i32, &str)] = &[(VoiceControl::Stop.raw(), "stop")];
    match MessageControl::try_from(opcode) {
        Ok(MessageControl::CharacterName) => &ACTORS,
        Ok(MessageControl::Color) => &[
            (0, "white"),
            (1, "blue"),
            (2, "red"),
            (3, "purple"),
            (4, "green"),
            (5, "cyan"),
            (6, "yellow"),
            (7, "flashing"),
        ],
        Ok(MessageControl::Voice) => VOICE_LABELS,
        _ => &[],
    }
}

impl crate::schema::AssetSchema for Token {
    fn register(graph: &mut crate::schema::Graph) -> crate::schema::TypeId {
        use crate::schema::{Shape, Tag, Variant};
        graph.declare::<Self>(|graph| {
            let expression = graph.register::<Expression>();
            let text = graph.register::<String>();
            let unit = graph.register::<()>();
            let mut variants = Vec::new();
            for &(opcode, name) in CONTROLS {
                let labels = labels(opcode);
                let ty = if labels.is_empty() {
                    expression
                } else {
                    let label =
                        graph.reserve(format!("{}::{name}::Label", std::any::type_name::<Self>()));
                    graph.define(
                        label,
                        Shape::Enum {
                            tag: Tag::External,
                            variants: labels
                                .iter()
                                .map(|&(_, name)| Variant::named(name, unit))
                                .collect(),
                        },
                    );
                    let operand = graph.reserve(format!(
                        "{}::{name}::Operand",
                        std::any::type_name::<Self>()
                    ));
                    graph.define(
                        operand,
                        Shape::Enum {
                            tag: Tag::Untagged,
                            variants: vec![
                                Variant::named("Label", label),
                                Variant::named("Expression", expression),
                            ],
                        },
                    );
                    operand
                };
                variants.push(Variant::named(name, ty));
            }
            variants.push(Variant::named(RAW, graph.register::<u8>()));
            let control = graph.reserve(format!("{}::Control", std::any::type_name::<Self>()));
            graph.define(
                control,
                Shape::Enum {
                    tag: Tag::External,
                    variants,
                },
            );
            Shape::Enum {
                tag: Tag::Untagged,
                variants: vec![
                    Variant::named("Text", text),
                    Variant::named("Control", control),
                ],
            }
        })
    }
}
const RAW: &str = "unresolved_byte";

impl Serialize for Token {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Self::Text { text } = self {
            return serializer.serialize_str(text);
        }
        let mut map = serializer.serialize_map(Some(1))?;
        match self {
            Self::Text { .. } => unreachable!(),
            Self::Raw { value } => map.serialize_entry(RAW, value)?,
            Self::Control { opcode, expression } => {
                let (_, name) = CONTROLS
                    .iter()
                    .find(|(code, _)| code == opcode)
                    .ok_or_else(|| serde::ser::Error::custom("unknown message control"))?;
                if let Some((_, label)) = expression
                    .constant()
                    .and_then(|value| labels(*opcode).iter().find(|(code, _)| *code == value))
                {
                    map.serialize_entry(name, label)?;
                } else {
                    map.serialize_entry(name, expression)?;
                }
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Token {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if let Value::String(text) = value {
            return Ok(Self::Text { text });
        }
        let Value::Object(map) = value else {
            return Err(D::Error::custom("expected text or a named message control"));
        };
        if map.len() != 1 {
            return Err(D::Error::custom("a message control has one name"));
        }
        let (name, value) = map.into_iter().next().unwrap();
        if name == RAW {
            return Ok(Self::Raw {
                value: serde_json::from_value(value).map_err(D::Error::custom)?,
            });
        }
        let &(opcode, _) = CONTROLS
            .iter()
            .find(|(_, control)| *control == name)
            .ok_or_else(|| D::Error::custom(format!("unknown message control {name}")))?;
        let expression = if let Value::String(name) = value {
            let &(value, _) = labels(opcode)
                .iter()
                .find(|(_, label)| *label == name)
                .ok_or_else(|| {
                    D::Error::custom(format!("unknown {name} value for message control"))
                })?;
            Expression::Constant(value)
        } else {
            serde_json::from_value(value).map_err(D::Error::custom)?
        };
        Ok(Self::Control { opcode, expression })
    }
}

impl Serialize for Message {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self
            .tokens
            .iter()
            .all(|token| matches!(token, Token::Text { .. }))
        {
            let text: String = self
                .tokens
                .iter()
                .filter_map(|token| match token {
                    Token::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            serializer.serialize_str(&text)
        } else {
            self.tokens.serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for Message {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self {
            tokens: match Document::deserialize(deserializer)? {
                Document::Text(text) if text.is_empty() => vec![],
                Document::Text(text) => vec![Token::Text { text }],
                Document::Parts(tokens) => tokens,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dialogue_is_text_with_named_controls_and_editable_values() {
        let document = json!([
            "Hello.", "", [{"actor_name":"lloyd"}, ", wait!", {"color":"red"},
                {"voice":1179693}, {"number":{"add":[{"state_i32":2064},1]}}, {"voice":"stop"}]
        ]);
        let mut graph = crate::schema::Graph::default();
        let schema = graph.register::<Vec<Message>>();
        let single = graph.register::<Message>();
        graph.export("assets::Messages", schema).unwrap();
        assert_eq!(graph.normalize(schema, document.clone()).unwrap(), document);
        let messages: Vec<Message> = serde_json::from_value(document.clone()).unwrap();
        assert_eq!(serde_json::to_value(&messages).unwrap(), document);
        assert!(messages[1].tokens.is_empty());
        assert_eq!(
            messages[2].tokens[0],
            Token::Control {
                opcode: 1,
                expression: Expression::Constant(1)
            }
        );
        assert_eq!(
            messages[2].tokens[2],
            Token::Control {
                opcode: 3,
                expression: Expression::Constant(2)
            }
        );
        for invalid in [
            json!({"tokens":[]}),
            json!([{"opcode":1,"expression":[0,1,48,0,32,255]}]),
            json!([{"actor_name":"invented"}]),
            json!([{"color":"red","voice":3}]),
            json!([{"number":{"add":[1]}}]),
            json!([{"number":{"mystery":[1,2]}}]),
        ] {
            assert!(graph.normalize(single, invalid.clone()).is_err());
            assert!(serde_json::from_value::<Message>(invalid).is_err());
        }
        let minimum = Message {
            tokens: vec![Token::Control {
                opcode: 1,
                expression: Expression::Constant(i32::MIN),
            }],
        };
        assert!(serde_json::to_value(minimum).is_ok());
    }
}
