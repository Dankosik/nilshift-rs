use serde::de::{
    Deserializer, IntoDeserializer, Visitor,
    value::{MapAccessDeserializer, MapDeserializer, SeqDeserializer},
};
use toml::{
    Spanned,
    de::{DeString, DeTable, DeValue},
};

pub(super) struct Setting<'de>(pub(super) Spanned<DeValue<'de>>);

impl<'de> IntoDeserializer<'de, toml::de::Error> for Setting<'de> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

fn entries<'de>(table: DeTable<'de>) -> impl Iterator<Item = (DeString<'de>, Setting<'de>)> {
    table
        .into_iter()
        .map(|(key, value)| (key.into_inner(), Setting(value)))
}

impl<'de> Deserializer<'de> for Setting<'de> {
    type Error = toml::de::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let span = self.0.span();
        match self.0.into_inner() {
            DeValue::Table(table) => MapDeserializer::new(entries(table)).deserialize_any(visitor),
            DeValue::Array(values) => {
                SeqDeserializer::new(values.into_iter().map(Setting)).deserialize_any(visitor)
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
