//! What a program's own types become as JSON values, and back.
//!
//! Owns: the `Wire` trait, its impls for the standard types, the
//! `wire_struct!` and `wire_enum!` macros for a type declared elsewhere
//! (renamed keys and enums with data included),
//! and `record!`, which declares a type and its JSON form in one place.
//! Never absorbs: text, which is `decode.rs` and `encode.rs`.
//! A number is an `f64`, so an integer travels exactly only within
//! ±2^53, and `from_value` refuses one outside its type or not whole
//! rather than rounding it. `Option` is `null` or the value, so
//! `Option<Option<T>>` and `Option<()>` cannot tell their two empties apart.

use crate::Value;

/// Why a value is not the type that was asked for.
///
/// Both parts come from the program and none from the value that was read, so
/// a `Mismatch` can be shown to whoever sent the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub why: &'static str,
    /// The innermost field it is about, by its name in the type. `None` if it
    /// is about the whole value.
    pub field: Option<&'static str>,
}

impl Mismatch {
    /// A mismatch of a whole value. [`wire_struct!`](crate::wire_struct) adds
    /// the field.
    pub const fn new(why: &'static str) -> Mismatch {
        Mismatch { why, field: None }
    }

    /// The same, in `field`, unless a field further in is already named.
    pub fn in_field(self, field: &'static str) -> Mismatch {
        Mismatch { field: self.field.or(Some(field)), ..self }
    }
}

pub trait Wire: Sized {
    fn to_value(&self) -> Value;
    fn from_value(value: &Value) -> Result<Self, Mismatch>;

    /// Reads a field whose key is absent from an object.
    ///
    /// The default refuses the missing key. `Option<T>` overrides this to
    /// return `None`; an explicit `null` still goes through `from_value`.
    fn from_missing() -> Result<Self, Mismatch> {
        Err(Mismatch::new("missing field"))
    }
}

impl Wire for Value {
    fn to_value(&self) -> Value {
        self.clone()
    }
    fn from_value(value: &Value) -> Result<Self, Mismatch> {
        Ok(value.clone())
    }
}

impl Wire for () {
    fn to_value(&self) -> Value {
        Value::Null
    }
    fn from_value(value: &Value) -> Result<Self, Mismatch> {
        match value {
            Value::Null => Ok(()),
            _ => Err(Mismatch::new("expected null")),
        }
    }
}

impl Wire for bool {
    fn to_value(&self) -> Value {
        Value::Bool(*self)
    }
    fn from_value(value: &Value) -> Result<Self, Mismatch> {
        match value {
            Value::Bool(b) => Ok(*b),
            _ => Err(Mismatch::new("expected a boolean")),
        }
    }
}

impl Wire for f64 {
    fn to_value(&self) -> Value {
        Value::Number(*self)
    }
    fn from_value(value: &Value) -> Result<Self, Mismatch> {
        match value {
            Value::Number(n) => Ok(*n),
            _ => Err(Mismatch::new("expected a number")),
        }
    }
}

/// The largest integer every `f64` up to it is exact for.
pub const EXACT: f64 = 9_007_199_254_740_992.0;

macro_rules! integer {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn to_value(&self) -> Value {
                Value::Number(*self as f64)
            }
            fn from_value(value: &Value) -> Result<Self, Mismatch> {
                let Value::Number(n) = value else { return Err(Mismatch::new("expected a number")) };
                if n.fract() != 0.0 || n.abs() > EXACT || *n < <$t>::MIN as f64 || *n > <$t>::MAX as f64 {
                    return Err(Mismatch::new(concat!("not a whole number that fits ", stringify!($t))));
                }
                Ok(*n as $t)
            }
        }
    )*};
}
integer!(u8, u16, u32, u64, usize, i8, i16, i32, i64);

impl Wire for String {
    fn to_value(&self) -> Value {
        Value::String(self.clone())
    }
    fn from_value(value: &Value) -> Result<Self, Mismatch> {
        match value {
            Value::String(s) => Ok(s.clone()),
            _ => Err(Mismatch::new("expected a string")),
        }
    }
}

impl<T: Wire> Wire for Option<T> {
    fn to_value(&self) -> Value {
        match self {
            Some(v) => v.to_value(),
            None => Value::Null,
        }
    }
    fn from_value(value: &Value) -> Result<Self, Mismatch> {
        match value {
            Value::Null => Ok(None),
            v => T::from_value(v).map(Some),
        }
    }
    fn from_missing() -> Result<Self, Mismatch> {
        Ok(None)
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn to_value(&self) -> Value {
        Value::Array(self.iter().map(Wire::to_value).collect())
    }
    fn from_value(value: &Value) -> Result<Self, Mismatch> {
        match value {
            Value::Array(items) => items.iter().map(T::from_value).collect(),
            _ => Err(Mismatch::new("expected an array")),
        }
    }
}

macro_rules! tuple {
    ($n:literal; $($t:ident $i:tt),*) => {
        impl<$($t: Wire),*> Wire for ($($t,)*) {
            fn to_value(&self) -> Value {
                Value::Array(vec![$(self.$i.to_value()),*])
            }
            fn from_value(value: &Value) -> Result<Self, Mismatch> {
                match value {
                    Value::Array(items) if items.len() == $n => Ok(($($t::from_value(&items[$i])?,)*)),
                    _ => Err(Mismatch::new(concat!("expected an array of ", $n))),
                }
            }
        }
    };
}
tuple!(2; A 0, B 1);
tuple!(3; A 0, B 1, C 2);
tuple!(4; A 0, B 1, C 2, D 3);

/// Implements [`Wire`] for a struct with named fields, as an object with
/// one key per field. The key is the field's name, or the text after `as`.
/// Give each field its own key: this is not checked. Reading refuses a key
/// the struct does not have; a missing key is refused unless the field is an
/// `Option`. An explicit `null` is still read by the field's `from_value`
/// implementation. A [`Mismatch`] in a field names that field, as the type
/// names it.
///
/// ```ignore
/// struct Point { x: f64, y: f64 }
/// json::wire_struct!(Point { x, y as "Y" });
/// ```
#[macro_export]
macro_rules! wire_struct {
    // The key of a field.
    (@key $field:ident) => {
        stringify!($field)
    };
    (@key $field:ident $key:literal) => {
        $key
    };
    // Reads the object `$value` as `$make { fields }`, for a struct or for a
    // variant with named fields. `$name` is what an error calls it.
    (@read $value:ident, [$($make:tt)+], [$($name:tt)+], { $($field:ident $(as $key:literal)?),* }) => {{
        const FIELDS: &[&str] = &[$($crate::wire_struct!(@key $field $($key)?)),*];
        let $crate::Value::Object(entries) = $value else {
            return Err($crate::Mismatch::new(concat!("expected an object for ", $($name)+)));
        };
        if entries.iter().any(|(key, _)| !FIELDS.contains(&key.as_str())) {
            return Err($crate::Mismatch::new(concat!("a key that ", $($name)+, " does not have")));
        }
        Ok($($make)+ { $($field: match $value.get($crate::wire_struct!(@key $field $($key)?)) {
            Some(present) => $crate::Wire::from_value(present),
            None => $crate::Wire::from_missing(),
        }.map_err(|m: $crate::Mismatch| m.in_field(stringify!($field)))?,)* })
    }};
    ($ty:ident { $($field:ident $(as $key:literal)?),* $(,)? }) => {
        impl $crate::Wire for $ty {
            fn to_value(&self) -> $crate::Value {
                $crate::Value::Object(vec![$((
                    $crate::wire_struct!(@key $field $($key)?).to_string(),
                    $crate::Wire::to_value(&self.$field),
                )),*])
            }
            fn from_value(value: &$crate::Value) -> Result<Self, $crate::Mismatch> {
                $crate::wire_struct!(@read value, [$ty], [stringify!($ty)], { $($field $(as $key)?),* })
            }
        }
    };
}

/// Implements [`Wire`] for an enum. A variant that carries nothing is its
/// name, `"Dot"`. A variant with one value is `{"Circle": value}`, and one
/// with named fields is `{"Rect": {"w": 1, "h": 2}}`, whose fields follow
/// the rules of [`wire_struct!`](crate::wire_struct), `as` too. A variant
/// with more than one unnamed value is not supported: give it one tuple.
///
/// ```ignore
/// enum Shape { Dot, Circle(f64), Line((f64, f64)), Rect { w: f64, h: f64 } }
/// json::wire_enum!(Shape { Dot, Circle(f64), Line((f64, f64)), Rect { w, h as "height" } });
/// ```
#[macro_export]
macro_rules! wire_enum {
    // Sorts the variants by their shape, one at a time, into three lists.
    (@sort $ty:ident [$($unit:tt)*] [$($one:tt)*] [$($named:tt)*] $variant:ident; $($rest:tt)*) => {
        $crate::wire_enum!(@sort $ty [$($unit)* $variant] [$($one)*] [$($named)*] $($rest)*);
    };
    (@sort $ty:ident [$($unit:tt)*] [$($one:tt)*] [$($named:tt)*] $variant:ident ($vty:ty); $($rest:tt)*) => {
        $crate::wire_enum!(@sort $ty [$($unit)*] [$($one)* $variant($vty)] [$($named)*] $($rest)*);
    };
    (@sort $ty:ident [$($unit:tt)*] [$($one:tt)*] [$($named:tt)*] $variant:ident { $($fields:tt)* }; $($rest:tt)*) => {
        $crate::wire_enum!(@sort $ty [$($unit)*] [$($one)*] [$($named)* $variant { $($fields)* }] $($rest)*);
    };
    (@sort $ty:ident
        [$($unit:ident)*]
        [$($one:ident($vty:ty))*]
        [$($named:ident { $($field:ident $(as $key:literal)?),+ })*]
    ) => {
        impl $crate::Wire for $ty {
            fn to_value(&self) -> $crate::Value {
                match self {
                    $($ty::$unit => $crate::Value::String(stringify!($unit).to_string()),)*
                    $($ty::$one(value) => $crate::Value::Object(vec![(
                        stringify!($one).to_string(),
                        $crate::Wire::to_value(value),
                    )]),)*
                    $($ty::$named { $($field),+ } => $crate::Value::Object(vec![(
                        stringify!($named).to_string(),
                        $crate::Value::Object(vec![$((
                            $crate::wire_struct!(@key $field $($key)?).to_string(),
                            $crate::Wire::to_value($field),
                        )),+]),
                    )]),)*
                }
            }
            fn from_value(value: &$crate::Value) -> Result<Self, $crate::Mismatch> {
                let unknown = $crate::Mismatch::new(concat!("not a variant of ", stringify!($ty)));
                match value {
                    $crate::Value::String(name) => match name.as_str() {
                        $(stringify!($unit) => Ok($ty::$unit),)*
                        _ => Err(unknown),
                    },
                    // Exactly one key, which names the variant.
                    $crate::Value::Object(entries) => match entries.as_slice() {
                        [(name, _inner)] => match name.as_str() {
                            $(stringify!($one) => Ok($ty::$one(<$vty as $crate::Wire>::from_value(_inner)?)),)*
                            $(stringify!($named) => $crate::wire_struct!(
                                @read _inner,
                                [$ty::$named],
                                [stringify!($ty), "::", stringify!($named)],
                                { $($field $(as $key)?),+ }
                            ),)*
                            _ => Err(unknown),
                        },
                        _ => Err(unknown),
                    },
                    _ => Err(unknown),
                }
            }
        }
    };
    ($ty:ident {
        $($variant:ident $(($vty:ty))? $({ $($field:ident $(as $key:literal)?),+ $(,)? })?),* $(,)?
    }) => {
        $crate::wire_enum!(@sort $ty [] [] [] $($variant $(($vty))? $({ $($field $(as $key)?),+ })?;)*);
    };
}

/// Declares a struct with named fields, or an enum, and implements [`Wire`]
/// for it, so the type and its JSON form cannot drift apart. Attributes and
/// visibility pass through unchanged. `as` after a field's type gives its key
/// in JSON. The forms are those of [`wire_struct!`](crate::wire_struct) and
/// [`wire_enum!`](crate::wire_enum).
///
/// ```ignore
/// json::record! {
///     #[derive(Debug, PartialEq)]
///     pub struct Point { pub x: f64, pub y: f64, label: Option<String> as "Label" }
/// }
/// json::record! {
///     pub enum Shape { Dot, Circle(f64), Rect { w: f64, h: f64 as "height" } }
/// }
/// ```
#[macro_export]
macro_rules! record {
    ($(#[$meta:meta])* $vis:vis struct $ty:ident {
        $($(#[$fmeta:meta])* $fvis:vis $field:ident : $fty:ty $(as $key:literal)?),* $(,)?
    }) => {
        $(#[$meta])* $vis struct $ty { $($(#[$fmeta])* $fvis $field: $fty),* }
        $crate::wire_struct!($ty { $($field $(as $key)?),* });
    };
    ($(#[$meta:meta])* $vis:vis enum $ty:ident {
        $(
            $(#[$vmeta:meta])* $variant:ident
            $(($vty:ty))?
            $({ $($(#[$fmeta:meta])* $field:ident : $fty:ty $(as $key:literal)?),+ $(,)? })?
        ),* $(,)?
    }) => {
        $(#[$meta])* $vis enum $ty {
            $($(#[$vmeta])* $variant $(($vty))? $({ $($(#[$fmeta])* $field: $fty),+ })?),*
        }
        $crate::wire_enum!($ty { $($variant $(($vty))? $({ $($field $(as $key)?),+ })?),* });
    };
}

/// Why text did not read as the type that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The text is not JSON.
    Text(crate::Refused),
    /// The text is JSON, but not of this type's shape.
    Shape(Mismatch),
}

/// `value` written as JSON text.
pub fn to_string<T: Wire>(value: &T) -> String {
    crate::encode(&value.to_value())
}

/// JSON text read as a `T`.
pub fn from_str<T: Wire>(text: &str) -> Result<T, Unreadable> {
    let value = crate::decode(text).map_err(Unreadable::Text)?;
    T::from_value(&value).map_err(Unreadable::Shape)
}

#[cfg(test)]
mod tests;
