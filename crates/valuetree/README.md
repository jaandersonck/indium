# valuetree

A format-neutral value tree mirroring serde's data model. `Value` captures the result of
serializing any `Serialize` type — including another format's own tree, such as
`serde_json::Value` or `toml::Table` — and can be deserialized into any `Deserialize`
type.

It exists so that a consumer (indium's `ConfigManager`) can hold, merge and inspect data
without committing to a storage format. This crate depends on `serde` only: no format
crate, no I/O, no `unsafe`.

## What it provides

- `Value`: `Null`, `Bool`, `Int(i64)`, `Float(f64)`, `String`, `Seq(Vec<Value>)`,
  `Map(BTreeMap<String, Value>)`, plus `kind()`, `deserialize_into::<T>()`, `Default`,
  and `From` impls for common primitives.
- `to_value<T: Serialize>(value) -> Result<Value, Error>`: any `Serialize` value or
  format tree -> `Value`.
- `Value::deserialize_into::<T>()`: `Value` -> any `Deserialize` type.
- `Serialize for Value`: a `Value` -> any serde format (write a tree back out).
- `Error`: `Type` (wrong shape for the requested type) or `Unsupported` (not
  representable as a `Value`); implements `serde::de::Error` and `serde::ser::Error`.

## Example

```rust
use serde::{Deserialize, Serialize};
use valuetree::Value;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ExaConfig {
    api_key: String,
    num_results: u32,
}

// any format's tree (here serde_json) -> Value
let tree = valuetree::to_value(serde_json::json!({
    "api_key": "k",
    "num_results": 8
})).unwrap();

// Value -> a concrete type
let config: ExaConfig = tree.deserialize_into().unwrap();
assert_eq!(config, ExaConfig { api_key: "k".into(), num_results: 8 });
```

## Semantics and limits

- Maps are string-keyed. A non-string map key is rejected by `to_value`
  (`Error::Unsupported`) rather than silently coerced.
- Integers are `i64`. Wider values (`u64` > `i64::MAX`, `i128`/`u128` out of range) are
  rejected with `Error::Unsupported`. Floats keep `NaN`/infinity.
- Enums use serde's externally tagged representation: `"Variant"` for a unit variant,
  `{"Variant": payload}` for any other.
- `Value::Null` deserializes to `()` and to `Option::None`.
- Deserialization is owned: the deserializer never borrows from its input, so
  `DeserializeOwned` types work without lifetime constraints.

## Tests

```
cargo test -p valuetree
```
