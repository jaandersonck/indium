//! A format-neutral value tree mirroring serde's data model.
//!
//! [`Value`] captures the result of serializing any `Serialize` type — including another
//! format's own tree, e.g. `serde_json::Value` or `toml::Table` — and can be deserialized
//! into any `Deserialize` type. It depends on serde only: no format crate, no I/O, no
//! `unsafe`.
//!
//! Maps are string-keyed: configuration sections are always named, and a non-string map
//! key is rejected by [`to_value`] rather than silently coerced. Integers are `i64`.

use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess,
    Visitor,
};
use serde::ser::{
    self, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// A value tree independent of the format it was read from.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Seq(Vec<Value>),
    Map(BTreeMap<String, Value>),
}

impl Value {
    /// Name of this kind of value, for error messages.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Int(_) => "integer",
            Value::Float(_) => "float",
            Value::String(_) => "string",
            Value::Seq(_) => "array",
            Value::Map(_) => "table",
        }
    }

    /// Deserialize this value into a concrete type.
    pub fn deserialize_into<'de, T: Deserialize<'de>>(self) -> Result<T, Error> {
        T::deserialize(self)
    }
}

impl Default for Value {
    fn default() -> Self {
        Value::Null
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Value::Bool(value)
    }
}
impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Value::Int(value)
    }
}
impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Value::Float(value)
    }
}
impl From<String> for Value {
    fn from(value: String) -> Self {
        Value::String(value)
    }
}
impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Value::String(value.to_owned())
    }
}

/// Errors raised while converting values or deserializing out of a [`Value`].
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// A value has the wrong shape for the type requested of it.
    Type(String),
    /// A value cannot be represented as a [`Value`] (e.g. a non-string map key, or an
    /// integer wider than `i64`).
    Unsupported(String),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Type(message) | Error::Unsupported(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for Error {}
impl de::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Error::Type(msg.to_string())
    }
}
impl ser::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Error::Unsupported(msg.to_string())
    }
}

/// Convert any `Serialize` value into a [`Value`]. Format adapters call this on their own
/// tree type at the edge, so nothing downstream depends on the storage format.
pub fn to_value<T: Serialize>(value: T) -> Result<Value, Error> {
    value.serialize(Value::Null)
}

// ---------------------------------------------------------------------------------------
// Value as a Serializer: any Serialize type (or format tree) -> Value
// ---------------------------------------------------------------------------------------

impl ser::Serializer for Value {
    type Ok = Value;
    type Error = Error;
    type SerializeSeq = SeqSerializer;
    type SerializeTuple = SeqSerializer;
    type SerializeTupleStruct = SeqSerializer;
    type SerializeTupleVariant = VariantSeqSerializer;
    type SerializeMap = MapSerializer;
    type SerializeStruct = MapSerializer;
    type SerializeStructVariant = VariantMapSerializer;

    fn serialize_bool(self, v: bool) -> Result<Value, Error> {
        Ok(Value::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_i16(self, v: i16) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_i32(self, v: i32) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_i64(self, v: i64) -> Result<Value, Error> {
        Ok(Value::Int(v))
    }
    fn serialize_i128(self, v: i128) -> Result<Value, Error> {
        i64::try_from(v)
            .map(Value::Int)
            .map_err(|_| Error::Unsupported(format!("integer {v} does not fit in i64")))
    }
    fn serialize_u8(self, v: u8) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_u16(self, v: u16) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_u32(self, v: u32) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_u64(self, v: u64) -> Result<Value, Error> {
        i64::try_from(v)
            .map(Value::Int)
            .map_err(|_| Error::Unsupported(format!("integer {v} does not fit in i64")))
    }
    fn serialize_u128(self, v: u128) -> Result<Value, Error> {
        i64::try_from(v)
            .map(Value::Int)
            .map_err(|_| Error::Unsupported(format!("integer {v} does not fit in i64")))
    }
    fn serialize_f32(self, v: f32) -> Result<Value, Error> {
        Ok(Value::Float(v.into()))
    }
    fn serialize_f64(self, v: f64) -> Result<Value, Error> {
        Ok(Value::Float(v))
    }
    fn serialize_char(self, v: char) -> Result<Value, Error> {
        Ok(Value::String(v.to_string()))
    }
    fn serialize_str(self, v: &str) -> Result<Value, Error> {
        Ok(Value::String(v.to_owned()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<Value, Error> {
        Ok(Value::Seq(v.iter().map(|b| Value::Int(i64::from(*b))).collect()))
    }
    fn serialize_none(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Value, Error> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Value, Error> {
        Ok(Value::String(variant.to_owned()))
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Value, Error> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Value, Error> {
        let mut map = BTreeMap::new();
        map.insert(variant.to_owned(), value.serialize(self)?);
        Ok(Value::Map(map))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<SeqSerializer, Error> {
        Ok(SeqSerializer {
            items: Vec::with_capacity(len.unwrap_or(0)),
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<SeqSerializer, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<SeqSerializer, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<VariantSeqSerializer, Error> {
        Ok(VariantSeqSerializer {
            variant,
            items: Vec::with_capacity(len),
        })
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<MapSerializer, Error> {
        Ok(MapSerializer {
            map: BTreeMap::new(),
            key: None,
        })
    }
    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<MapSerializer, Error> {
        self.serialize_map(Some(len))
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<VariantMapSerializer, Error> {
        Ok(VariantMapSerializer {
            variant,
            map: BTreeMap::new(),
        })
    }
}

pub struct SeqSerializer {
    items: Vec<Value>,
}
impl SerializeSeq for SeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        self.items.push(value.serialize(Value::Null)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Seq(self.items))
    }
}
impl SerializeTuple for SeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, Error> {
        SerializeSeq::end(self)
    }
}
impl SerializeTupleStruct for SeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, Error> {
        SerializeSeq::end(self)
    }
}

pub struct VariantSeqSerializer {
    variant: &'static str,
    items: Vec<Value>,
}
impl SerializeTupleVariant for VariantSeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        self.items.push(value.serialize(Value::Null)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        let mut map = BTreeMap::new();
        map.insert(self.variant.to_owned(), Value::Seq(self.items));
        Ok(Value::Map(map))
    }
}

pub struct MapSerializer {
    map: BTreeMap<String, Value>,
    key: Option<String>,
}
impl SerializeMap for MapSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Error> {
        match key.serialize(Value::Null)? {
            Value::String(key) => {
                self.key = Some(key);
                Ok(())
            }
            other => Err(Error::Unsupported(format!(
                "map keys must be strings, found {}",
                other.kind()
            ))),
        }
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        let key = self
            .key
            .take()
            .ok_or_else(|| Error::Unsupported("value serialized before key".into()))?;
        self.map.insert(key, value.serialize(Value::Null)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Map(self.map))
    }
}
impl SerializeStruct for MapSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.map
            .insert(key.to_owned(), value.serialize(Value::Null)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Map(self.map))
    }
}

pub struct VariantMapSerializer {
    variant: &'static str,
    map: BTreeMap<String, Value>,
}
impl SerializeStructVariant for VariantMapSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.map
            .insert(key.to_owned(), value.serialize(Value::Null)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        let mut outer = BTreeMap::new();
        outer.insert(self.variant.to_owned(), Value::Map(self.map));
        Ok(Value::Map(outer))
    }
}

/// Serialize a `Value` into any serde format (e.g. write a tree back out).
impl Serialize for Value {
    fn serialize<S: ser::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(v) => serializer.serialize_bool(*v),
            Value::Int(v) => serializer.serialize_i64(*v),
            Value::Float(v) => serializer.serialize_f64(*v),
            Value::String(v) => serializer.serialize_str(v),
            Value::Seq(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Value::Map(map) => {
                let mut map_ser = serializer.serialize_map(Some(map.len()))?;
                for (key, value) in map {
                    map_ser.serialize_entry(key, value)?;
                }
                map_ser.end()
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Value as a Deserializer: Value -> any Deserialize type
// ---------------------------------------------------------------------------------------

impl<'de> Deserializer<'de> for Value {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Null => visitor.visit_unit(),
            Value::Bool(v) => visitor.visit_bool(v),
            Value::Int(v) => visitor.visit_i64(v),
            Value::Float(v) => visitor.visit_f64(v),
            Value::String(v) => visitor.visit_string(v),
            Value::Seq(items) => visitor.visit_seq(SeqDeserializer {
                iter: items.into_iter(),
            }),
            Value::Map(map) => visitor.visit_map(MapDeserializer {
                iter: map.into_iter(),
                value: None,
            }),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Null => visitor.visit_none(),
            other => visitor.visit_some(other),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        // serde's externally tagged representation: `"Variant"` for a unit variant,
        // `{ "Variant": payload }` for any other.
        let (variant, value) = match self {
            Value::String(variant) => (variant, None),
            Value::Map(mut map) if map.len() == 1 => {
                let (variant, value) = map.pop_first().expect("length checked above");
                (variant, Some(value))
            }
            other => {
                return Err(Error::Type(format!(
                    "expected enum variant, found {}",
                    other.kind()
                )));
            }
        };
        visitor.visit_enum(EnumDeserializer { variant, value })
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct
        identifier ignored_any
    }
}

struct SeqDeserializer {
    iter: std::vec::IntoIter<Value>,
}
impl<'de> SeqAccess<'de> for SeqDeserializer {
    type Error = Error;
    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        match self.iter.next() {
            Some(value) => seed.deserialize(value).map(Some),
            None => Ok(None),
        }
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.iter.len())
    }
}

struct MapDeserializer {
    iter: std::collections::btree_map::IntoIter<String, Value>,
    value: Option<Value>,
}
impl<'de> MapAccess<'de> for MapDeserializer {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        match self.iter.next() {
            Some((key, value)) => {
                self.value = Some(value);
                seed.deserialize(Value::String(key)).map(Some)
            }
            None => Ok(None),
        }
    }
    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let value = self
            .value
            .take()
            .ok_or_else(|| Error::Type("value requested before key".into()))?;
        seed.deserialize(value)
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.iter.len())
    }
}

struct EnumDeserializer {
    variant: String,
    value: Option<Value>,
}
impl<'de> EnumAccess<'de> for EnumDeserializer {
    type Error = Error;
    type Variant = VariantDeserializer;
    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), Error> {
        let variant = seed.deserialize(Value::String(self.variant))?;
        Ok((variant, VariantDeserializer { value: self.value }))
    }
}

struct VariantDeserializer {
    value: Option<Value>,
}
impl<'de> VariantAccess<'de> for VariantDeserializer {
    type Error = Error;
    fn unit_variant(self) -> Result<(), Error> {
        match self.value {
            None | Some(Value::Null) => Ok(()),
            Some(other) => Err(Error::Type(format!(
                "expected unit variant, found {}",
                other.kind()
            ))),
        }
    }
    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        match self.value {
            Some(value) => seed.deserialize(value),
            None => Err(Error::Type("expected newtype variant payload".into())),
        }
    }
    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Some(Value::Seq(items)) => visitor.visit_seq(SeqDeserializer {
                iter: items.into_iter(),
            }),
            Some(other) => Err(Error::Type(format!(
                "expected tuple variant payload, found {}",
                other.kind()
            ))),
            None => Err(Error::Type("expected tuple variant payload".into())),
        }
    }
    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self.value {
            Some(Value::Map(map)) => visitor.visit_map(MapDeserializer {
                iter: map.into_iter(),
                value: None,
            }),
            Some(other) => Err(Error::Type(format!(
                "expected struct variant payload, found {}",
                other.kind()
            ))),
            None => Err(Error::Type("expected struct variant payload".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Sample {
        count: u32,
        name: Option<String>,
        tags: Vec<String>,
        mode: Mode,
        ratio: f64,
        flag: bool,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Mode {
        Fast,
        Custom(u32),
        Named { name: String },
    }

    fn sample() -> Sample {
        Sample {
            count: 8,
            name: Some("n".into()),
            tags: vec!["a".into(), "b".into()],
            mode: Mode::Named { name: "x".into() },
            ratio: 0.5,
            flag: true,
        }
    }

    #[test]
    fn struct_round_trips() {
        let original = sample();
        let value = to_value(&original).unwrap();
        let back: Sample = value.deserialize_into().unwrap();
        assert_eq!(original, back);
    }

    #[test]
    fn all_enum_shapes_round_trip() {
        for mode in [Mode::Fast, Mode::Custom(3), Mode::Named { name: "x".into() }] {
            let original = Sample { mode, ..sample() };
            let back: Sample = to_value(&original).unwrap().deserialize_into().unwrap();
            assert_eq!(original, back);
        }
    }

    #[test]
    fn null_is_none_for_options() {
        assert_eq!(Value::Null.deserialize_into::<Option<String>>().unwrap(), None);
        let map: BTreeMap<String, Value> =
            [("name".to_owned(), Value::Null)].into_iter().collect();
        let value = Value::Map(map);
        #[derive(Deserialize)]
        struct Opt {
            name: Option<String>,
        }
        let opt: Opt = value.deserialize_into().unwrap();
        assert_eq!(opt.name, None);
    }

    #[test]
    fn serialize_matches_the_format() {
        let value = to_value(sample()).unwrap();
        let json = serde_json::to_value(&value).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "count": 8, "name": "n", "tags": ["a", "b"],
                "mode": {"Named": {"name": "x"}}, "ratio": 0.5, "flag": true
            })
        );
    }

    #[test]
    fn format_trees_convert_to_values() {
        let from_json = to_value(serde_json::json!({"a": [1, 2]})).unwrap();
        assert_eq!(
            from_json,
            Value::Map(
                [(
                    "a".to_owned(),
                    Value::Seq(vec![Value::Int(1), Value::Int(2)])
                )]
                .into_iter()
                .collect()
            )
        );
    }

    #[test]
    fn non_string_map_keys_are_rejected() {
        let mut map = BTreeMap::new();
        map.insert(1u32, 2u32);
        assert!(matches!(to_value(map).unwrap_err(), Error::Unsupported(_)));
    }

    #[test]
    fn integers_outside_i64_are_rejected() {
        assert!(matches!(to_value(u64::MAX).unwrap_err(), Error::Unsupported(_)));
        assert_eq!(to_value(i64::MAX).unwrap(), Value::Int(i64::MAX));
        assert_eq!(to_value(-1i64).unwrap(), Value::Int(-1));
    }

    #[test]
    fn wrong_shape_reports_the_expected_type() {
        let value = to_value(serde_json::json!({"count": "eight"})).unwrap();
        let err = value.deserialize_into::<Sample>().unwrap_err();
        assert!(err.to_string().contains("invalid type"), "{err}");
        assert!(err.to_string().contains("u32"), "{err}");
    }

    #[test]
    fn missing_fields_are_reported() {
        let value = to_value(serde_json::json!({"count": 1})).unwrap();
        let err = value.deserialize_into::<Sample>().unwrap_err();
        assert!(err.to_string().contains("missing field"), "{err}");
    }
}
