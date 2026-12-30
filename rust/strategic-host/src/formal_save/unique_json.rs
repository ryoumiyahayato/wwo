//! Native binary objects already reject duplicate keys. Preserve the same
//! invariant when importing a historical JSON slot: reading straight to Value
//! would silently choose the last migration, receipt or completion marker.
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::fmt;

pub(super) struct UniqueJson(pub(super) Value);

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct Node;
        impl<'de> Visitor<'de> for Node {
            type Value = UniqueJson;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a native JSON value without duplicate object keys")
            }
            fn visit_unit<E: de::Error>(self) -> Result<UniqueJson, E> { Ok(UniqueJson(Value::Null)) }
            fn visit_bool<E: de::Error>(self, n: bool) -> Result<UniqueJson, E> { Ok(UniqueJson(n.into())) }
            fn visit_i64<E: de::Error>(self, n: i64) -> Result<UniqueJson, E> { Ok(UniqueJson(n.into())) }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<UniqueJson, E> { Ok(UniqueJson(n.into())) }
            fn visit_f64<E: de::Error>(self, n: f64) -> Result<UniqueJson, E> {
                serde_json::Number::from_f64(n).map(|n| UniqueJson(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number in native JSON"))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<UniqueJson, E> { Ok(UniqueJson(s.into())) }
            fn visit_string<E: de::Error>(self, s: String) -> Result<UniqueJson, E> { Ok(UniqueJson(s.into())) }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<UniqueJson, A::Error> {
                let mut values = Vec::new();
                while let Some(UniqueJson(v)) = seq.next_element()? { values.push(v); }
                Ok(UniqueJson(Value::Array(values)))
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<UniqueJson, M::Error> {
                let mut values = serde_json::Map::new();
                while let Some((k, UniqueJson(v))) = map.next_entry::<String, UniqueJson>()? {
                    if values.insert(k, v).is_some() {
                        return Err(de::Error::custom("duplicate object key in native JSON"));
                    }
                }
                Ok(UniqueJson(Value::Object(values)))
            }
        }
        decoder.deserialize_any(Node)
    }
}
