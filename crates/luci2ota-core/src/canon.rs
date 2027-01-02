//! Deterministic canonical JSON serialization.
//!
//! Wave164: a direct canonical `serde::Serializer` (object keys
//! sorted at every depth, -0.0 canonicalizes to 0.0, integer 1 and
//! float 1.0 remain distinct). The previous form round-tripped
//! through `serde_json::to_value`, whose recursive conversion
//! stack-overflowed on deeply nested values and spelled -0.0 and
//! 0.0 as distinct content.

use serde::ser::{
    SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};
use serde::Serialize;
use thiserror::Error;

/// Errors returned during canonical serialization.
#[derive(Debug, Error)]
pub enum CanonError {
    #[error("failed to convert value into JSON AST: {0}")]
    ToValue(#[from] serde_json::Error),
    #[error("canonical serialization failed: {0}")]
    Message(String),
}

impl serde::ser::Error for CanonError {
    fn custom<T: std::fmt::Display>(msg: T) -> Self {
        CanonError::Message(msg.to_string())
    }
}

/// Serialize any `Serialize` value into deterministic canonical JSON
/// bytes with lexicographically sorted object keys at every depth.
pub fn to_canonical_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, CanonError> {
    let mut ser = CanonSerializer {
        out: Vec::with_capacity(256),
    };
    value.serialize(&mut ser)?;
    Ok(ser.out)
}

struct CanonSerializer {
    out: Vec<u8>,
}

impl CanonSerializer {
    fn string(&mut self, s: &str) -> Result<(), CanonError> {
        serde_json::to_writer(&mut self.out, s)?;
        Ok(())
    }
    fn float(&mut self, f: f64) {
        if f == 0.0 {
            self.out.extend_from_slice(b"0.0");
        } else if let Some(n) = serde_json::Number::from_f64(f) {
            self.out.extend_from_slice(n.to_string().as_bytes());
        } else {
            self.out.extend_from_slice(b"null");
        }
    }
}

impl<'a> serde::Serializer for &'a mut CanonSerializer {
    type Ok = ();
    type Error = CanonError;
    type SerializeSeq = SeqSer<'a>;
    type SerializeTuple = SeqSer<'a>;
    type SerializeTupleStruct = SeqSer<'a>;
    type SerializeTupleVariant = TupleVariantSer<'a>;
    type SerializeMap = MapSer<'a>;
    type SerializeStruct = MapSer<'a>;
    type SerializeStructVariant = StructVariantSer<'a>;

    fn serialize_bool(self, v: bool) -> Result<(), CanonError> {
        self.out
            .extend_from_slice(if v { b"true" } else { b"false" });
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<(), CanonError> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i16(self, v: i16) -> Result<(), CanonError> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i32(self, v: i32) -> Result<(), CanonError> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i64(self, v: i64) -> Result<(), CanonError> {
        self.out.extend_from_slice(v.to_string().as_bytes());
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> Result<(), CanonError> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u16(self, v: u16) -> Result<(), CanonError> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u32(self, v: u32) -> Result<(), CanonError> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u64(self, v: u64) -> Result<(), CanonError> {
        self.out.extend_from_slice(v.to_string().as_bytes());
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> Result<(), CanonError> {
        self.serialize_f64(v as f64)
    }
    fn serialize_f64(self, v: f64) -> Result<(), CanonError> {
        self.float(v);
        Ok(())
    }
    fn serialize_char(self, v: char) -> Result<(), CanonError> {
        let mut buf = [0u8; 4];
        self.string(v.encode_utf8(&mut buf))
    }
    fn serialize_str(self, v: &str) -> Result<(), CanonError> {
        self.string(v)
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<(), CanonError> {
        self.out.push(b'[');
        for (i, b) in v.iter().enumerate() {
            if i > 0 {
                self.out.push(b',');
            }
            self.out.extend_from_slice(b.to_string().as_bytes());
        }
        self.out.push(b']');
        Ok(())
    }
    fn serialize_none(self) -> Result<(), CanonError> {
        self.serialize_unit()
    }
    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), CanonError> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), CanonError> {
        self.out.extend_from_slice(b"null");
        Ok(())
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), CanonError> {
        self.serialize_unit()
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _idx: u32,
        variant: &'static str,
    ) -> Result<(), CanonError> {
        self.string(variant)
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        v: &T,
    ) -> Result<(), CanonError> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _idx: u32,
        variant: &'static str,
        v: &T,
    ) -> Result<(), CanonError> {
        self.out.push(b'{');
        self.string(variant)?;
        self.out.push(b':');
        v.serialize(&mut *self)?;
        self.out.push(b'}');
        Ok(())
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<SeqSer<'a>, CanonError> {
        self.out.push(b'[');
        Ok(SeqSer {
            ser: self,
            first: true,
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<SeqSer<'a>, CanonError> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<SeqSer<'a>, CanonError> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _idx: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<TupleVariantSer<'a>, CanonError> {
        self.out.push(b'{');
        self.string(variant)?;
        self.out.extend_from_slice(b":[");
        Ok(TupleVariantSer {
            ser: self,
            first: true,
        })
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<MapSer<'a>, CanonError> {
        Ok(MapSer {
            ser: self,
            entries: Vec::new(),
            key: None,
        })
    }
    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<MapSer<'a>, CanonError> {
        self.serialize_map(Some(len))
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _idx: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<StructVariantSer<'a>, CanonError> {
        self.out.push(b'{');
        self.string(variant)?;
        self.out.push(b':');
        Ok(StructVariantSer {
            ser: self,
            entries: Vec::new(),
        })
    }
}

pub struct SeqSer<'a> {
    ser: &'a mut CanonSerializer,
    first: bool,
}
impl SeqSer<'_> {
    fn elem<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), CanonError> {
        if !self.first {
            self.ser.out.push(b',');
        }
        self.first = false;
        v.serialize(&mut *self.ser)
    }
}
impl SerializeSeq for SeqSer<'_> {
    type Ok = ();
    type Error = CanonError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), CanonError> {
        self.elem(v)
    }
    fn end(self) -> Result<(), CanonError> {
        self.ser.out.push(b']');
        Ok(())
    }
}
impl SerializeTuple for SeqSer<'_> {
    type Ok = ();
    type Error = CanonError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), CanonError> {
        self.elem(v)
    }
    fn end(self) -> Result<(), CanonError> {
        self.ser.out.push(b']');
        Ok(())
    }
}
impl SerializeTupleStruct for SeqSer<'_> {
    type Ok = ();
    type Error = CanonError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), CanonError> {
        self.elem(v)
    }
    fn end(self) -> Result<(), CanonError> {
        self.ser.out.push(b']');
        Ok(())
    }
}

pub struct TupleVariantSer<'a> {
    ser: &'a mut CanonSerializer,
    first: bool,
}
impl SerializeTupleVariant for TupleVariantSer<'_> {
    type Ok = ();
    type Error = CanonError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), CanonError> {
        if !self.first {
            self.ser.out.push(b',');
        }
        self.first = false;
        v.serialize(&mut *self.ser)
    }
    fn end(self) -> Result<(), CanonError> {
        self.ser.out.extend_from_slice(b"]}");
        Ok(())
    }
}

/// Map keys are captured through a key serializer (strings, numbers,
/// bools — matching serde_json object key conversion), values are
/// serialized into buffers, then entries emit sorted by key.
pub struct MapSer<'a> {
    ser: &'a mut CanonSerializer,
    entries: Vec<(String, Vec<u8>)>,
    key: Option<String>,
}
impl MapSer<'_> {
    fn finish(self) -> Result<(), CanonError> {
        let mut entries = self.entries;
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        self.ser.out.push(b'{');
        for (i, (k, v)) in entries.iter().enumerate() {
            if i > 0 {
                self.ser.out.push(b',');
            }
            self.ser.string(k)?;
            self.ser.out.push(b':');
            self.ser.out.extend_from_slice(v);
        }
        self.ser.out.push(b'}');
        Ok(())
    }
}
impl SerializeMap for MapSer<'_> {
    type Ok = ();
    type Error = CanonError;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, k: &T) -> Result<(), CanonError> {
        self.key = Some(capture_key(k)?);
        Ok(())
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), CanonError> {
        let key = self
            .key
            .take()
            .ok_or_else(|| CanonError::Message("map value without key".into()))?;
        let mut buf = CanonSerializer { out: Vec::new() };
        v.serialize(&mut buf)?;
        self.entries.push((key, buf.out));
        Ok(())
    }
    fn serialize_entry<K: ?Sized + Serialize, V: ?Sized + Serialize>(
        &mut self,
        k: &K,
        v: &V,
    ) -> Result<(), CanonError> {
        self.serialize_key(k)?;
        self.serialize_value(v)
    }
    fn end(self) -> Result<(), CanonError> {
        self.finish()
    }
}
impl SerializeStruct for MapSer<'_> {
    type Ok = ();
    type Error = CanonError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        k: &'static str,
        v: &T,
    ) -> Result<(), CanonError> {
        self.key = Some(k.to_string());
        self.serialize_value(v)
    }
    fn end(self) -> Result<(), CanonError> {
        self.finish()
    }
}

pub struct StructVariantSer<'a> {
    ser: &'a mut CanonSerializer,
    entries: Vec<(String, Vec<u8>)>,
}
impl SerializeStructVariant for StructVariantSer<'_> {
    type Ok = ();
    type Error = CanonError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        k: &'static str,
        v: &T,
    ) -> Result<(), CanonError> {
        let mut buf = CanonSerializer { out: Vec::new() };
        v.serialize(&mut buf)?;
        self.entries.push((k.to_string(), buf.out));
        Ok(())
    }
    fn end(self) -> Result<(), CanonError> {
        let mut entries = self.entries;
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        self.ser.out.push(b'{');
        for (i, (k, v)) in entries.iter().enumerate() {
            if i > 0 {
                self.ser.out.push(b',');
            }
            self.ser.string(k)?;
            self.ser.out.push(b':');
            self.ser.out.extend_from_slice(v);
        }
        self.ser.out.extend_from_slice(b"}}");
        Ok(())
    }
}

fn capture_key<T: ?Sized + Serialize>(k: &T) -> Result<String, CanonError> {
    struct KeySer;
    impl serde::Serializer for KeySer {
        type Ok = String;
        type Error = CanonError;
        type SerializeSeq = serde::ser::Impossible<String, CanonError>;
        type SerializeTuple = serde::ser::Impossible<String, CanonError>;
        type SerializeTupleStruct = serde::ser::Impossible<String, CanonError>;
        type SerializeTupleVariant = serde::ser::Impossible<String, CanonError>;
        type SerializeMap = serde::ser::Impossible<String, CanonError>;
        type SerializeStruct = serde::ser::Impossible<String, CanonError>;
        type SerializeStructVariant = serde::ser::Impossible<String, CanonError>;
        fn serialize_str(self, v: &str) -> Result<String, CanonError> {
            Ok(v.to_string())
        }
        fn serialize_char(self, v: char) -> Result<String, CanonError> {
            Ok(v.to_string())
        }
        fn serialize_i64(self, v: i64) -> Result<String, CanonError> {
            Ok(v.to_string())
        }
        fn serialize_i32(self, v: i32) -> Result<String, CanonError> {
            Ok(v.to_string())
        }
        fn serialize_u64(self, v: u64) -> Result<String, CanonError> {
            Ok(v.to_string())
        }
        fn serialize_u32(self, v: u32) -> Result<String, CanonError> {
            Ok(v.to_string())
        }
        fn serialize_bool(self, v: bool) -> Result<String, CanonError> {
            Ok(v.to_string())
        }
        fn serialize_f64(self, v: f64) -> Result<String, CanonError> {
            Ok(serde_json::Number::from_f64(v)
                .map(|n| n.to_string())
                .unwrap_or_else(|| "null".into()))
        }
        fn serialize_unit_variant(
            self,
            _n: &'static str,
            _i: u32,
            variant: &'static str,
        ) -> Result<String, CanonError> {
            Ok(variant.to_string())
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _n: &'static str,
            v: &T,
        ) -> Result<String, CanonError> {
            v.serialize(KeySer)
        }
        fn serialize_i8(self, v: i8) -> Result<String, CanonError> {
            self.serialize_i64(v as i64)
        }
        fn serialize_i16(self, v: i16) -> Result<String, CanonError> {
            self.serialize_i64(v as i64)
        }
        fn serialize_u8(self, v: u8) -> Result<String, CanonError> {
            self.serialize_u64(v as u64)
        }
        fn serialize_u16(self, v: u16) -> Result<String, CanonError> {
            self.serialize_u64(v as u64)
        }
        fn serialize_f32(self, v: f32) -> Result<String, CanonError> {
            self.serialize_f64(v as f64)
        }
        fn serialize_bytes(self, _v: &[u8]) -> Result<String, CanonError> {
            Err(CanonError::Message("bytes map key".into()))
        }
        fn serialize_none(self) -> Result<String, CanonError> {
            Err(CanonError::Message("none map key".into()))
        }
        fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<String, CanonError> {
            v.serialize(KeySer)
        }
        fn serialize_unit(self) -> Result<String, CanonError> {
            Err(CanonError::Message("unit map key".into()))
        }
        fn serialize_unit_struct(self, _n: &'static str) -> Result<String, CanonError> {
            Err(CanonError::Message("unit map key".into()))
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _n: &'static str,
            _i: u32,
            _var: &'static str,
            _v: &T,
        ) -> Result<String, CanonError> {
            Err(CanonError::Message("variant map key".into()))
        }
        fn serialize_seq(self, _l: Option<usize>) -> Result<Self::SerializeSeq, CanonError> {
            Err(CanonError::Message("seq map key".into()))
        }
        fn serialize_tuple(self, _l: usize) -> Result<Self::SerializeTuple, CanonError> {
            Err(CanonError::Message("tuple map key".into()))
        }
        fn serialize_tuple_struct(
            self,
            _n: &'static str,
            _l: usize,
        ) -> Result<Self::SerializeTupleStruct, CanonError> {
            Err(CanonError::Message("tuple map key".into()))
        }
        fn serialize_tuple_variant(
            self,
            _n: &'static str,
            _i: u32,
            _var: &'static str,
            _l: usize,
        ) -> Result<Self::SerializeTupleVariant, CanonError> {
            Err(CanonError::Message("variant map key".into()))
        }
        fn serialize_map(self, _l: Option<usize>) -> Result<Self::SerializeMap, CanonError> {
            Err(CanonError::Message("map map key".into()))
        }
        fn serialize_struct(
            self,
            _n: &'static str,
            _l: usize,
        ) -> Result<Self::SerializeStruct, CanonError> {
            Err(CanonError::Message("struct map key".into()))
        }
        fn serialize_struct_variant(
            self,
            _n: &'static str,
            _i: u32,
            _var: &'static str,
            _l: usize,
        ) -> Result<Self::SerializeStructVariant, CanonError> {
            Err(CanonError::Message("variant map key".into()))
        }
    }
    k.serialize(KeySer)
}
