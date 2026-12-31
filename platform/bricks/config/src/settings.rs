use std::path::Path;

use serde::de::{
    DeserializeOwned, Deserializer, IntoDeserializer, Visitor,
    value::{MapAccessDeserializer, MapDeserializer, SeqDeserializer},
};
use toml::{
    Spanned,
    de::{DeString, DeTable, DeValue},
};

use crate::{Error, ErrorClass, read_regular_file};

const CONFIG_FILE_FIELD: &str = "file";
const SETTINGS_BYTES: usize = 1 << 20;

pub fn load_settings<T: DeserializeOwned>(path: &Path) -> Result<T, Error> {
    let input = read_document(path, SETTINGS_BYTES)?;
    let table = parse_document(&input)?;
    let value = Spanned::new(table.span(), DeValue::Table(table.into_inner()));
    decode_section(NamedStructsDeserializer(value), "document")
}

pub(super) fn read_document(path: &Path, limit: usize) -> Result<String, Error> {
    let bytes = read_regular_file(path, limit, CONFIG_FILE_FIELD)?;
    String::from_utf8(bytes).map_err(|_| Error {
        class: ErrorClass::InvalidUtf8,
        field: CONFIG_FILE_FIELD,
    })
}

pub(super) fn parse_document(input: &str) -> Result<Spanned<DeTable<'_>>, Error> {
    let table = DeTable::parse(input).map_err(|_| Error::invalid("document"))?;
    if table.get_ref().is_empty() {
        return Err(Error::invalid("document"));
    }
    Ok(table)
}

pub(super) fn decode_section<'de, T: DeserializeOwned>(
    deserializer: impl Deserializer<'de>,
    field: &'static str,
) -> Result<T, Error> {
    let mut ignored = false;
    let settings = serde_ignored::deserialize(deserializer, |_| ignored = true)
        .map_err(|_| Error::invalid(field))?;
    if ignored {
        return Err(Error::invalid(field));
    }
    Ok(settings)
}

pub(super) struct NamedStructsDeserializer<'de>(pub(super) Spanned<DeValue<'de>>);

impl<'de> IntoDeserializer<'de, toml::de::Error> for NamedStructsDeserializer<'de> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

fn entries<'de>(
    table: DeTable<'de>,
) -> impl Iterator<Item = (DeString<'de>, NamedStructsDeserializer<'de>)> {
    table
        .into_iter()
        .map(|(key, value)| (key.into_inner(), NamedStructsDeserializer(value)))
}

impl<'de> Deserializer<'de> for NamedStructsDeserializer<'de> {
    type Error = toml::de::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let span = self.0.span();
        match self.0.into_inner() {
            DeValue::Table(table) => MapDeserializer::new(entries(table)).deserialize_any(visitor),
            DeValue::Array(values) => {
                SeqDeserializer::new(values.into_iter().map(NamedStructsDeserializer))
                    .deserialize_any(visitor)
            }
            scalar => Spanned::new(span, scalar)
                .into_deserializer()
                .deserialize_any(visitor),
        }
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.0.get_ref().is_array() {
            return Err(serde::de::Error::custom("expected a table"));
        }
        self.deserialize_any(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_map(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        let span = self.0.span();
        match self.0.into_inner() {
            DeValue::Table(table) if table.len() == 1 => {
                let map = MapDeserializer::new(entries(table));
                visitor.visit_enum(MapAccessDeserializer::new(map))
            }
            other => Spanned::new(span, other)
                .into_deserializer()
                .deserialize_enum(name, variants, visitor),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct identifier ignored_any
    }
}
