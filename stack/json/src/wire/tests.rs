//! `Wire`, `record!`, `to_string` and `from_str`: a declared type reads
//! back only from values of its own shape.

use crate::{from_str, to_string, Mismatch, Unreadable, Value, Wire};

crate::record! {
    /// A pin on a map.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Pin {
        pub label: String,
        pub at: (f64, f64),
        pub count: u32,
        note: Option<String>,
        pub kind: Kind,
    }
}

crate::record! {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Kind { Cafe, Park }
}

crate::record! {
    #[derive(Debug, PartialEq)]
    pub struct RequiredValue { pub value: Value }
}

crate::record! {
    #[derive(Debug, PartialEq)]
    pub struct RequiredUnit { pub unit: () }
}

crate::record! {
    #[derive(Debug, PartialEq)]
    pub struct OptionalValue { pub value: Option<Value> }
}

crate::record! {
    #[derive(Debug, PartialEq)]
    pub struct Panel { pub tilt: f64, pub azimuth: f64 }
}

crate::record! {
    #[derive(Debug, PartialEq)]
    pub struct Site { pub latitude: f64, pub panels: Vec<Panel>, pub spare: Option<Panel>, pub albedo: Option<f64> }
}

crate::record! {
    #[derive(Debug, PartialEq)]
    pub struct Account {
        pub user_id: u32 as "userId",
        pub nick_name: Option<String> as "nickName",
        pub active: bool,
    }
}

crate::record! {
    #[derive(Debug, PartialEq)]
    pub enum Shape {
        Dot,
        /// One value.
        Circle(f64),
        Line((f64, f64)),
        Rect { width: f64, height: Option<f64> as "Height" },
        Group(Vec<Shape>),
    }
}

/// Declared without `record!`.
#[derive(Debug, PartialEq)]
enum Reply {
    Empty,
    Count(u8),
    Named { first_name: String },
}
crate::wire_enum!(Reply { Empty, Count(u8), Named { first_name as "firstName", }, });

#[derive(Debug, PartialEq)]
struct Token {
    kind: String,
}
crate::wire_struct!(Token { kind as "type" });

#[test]
fn a_renamed_field_uses_its_key_both_ways() {
    let account = Account { user_id: 7, nick_name: Some("Bo".into()), active: true };
    let text = r#"{"userId":7,"nickName":"Bo","active":true}"#;
    assert_eq!(to_string(&account), text);
    assert_eq!(from_str::<Account>(text), Ok(account));
    assert_eq!(
        from_str::<Account>(r#"{"userId":7,"active":true}"#),
        Ok(Account { user_id: 7, nick_name: None, active: true }),
    );
    // The name in the type is not a key.
    assert_eq!(
        from_str::<Account>(r#"{"user_id":7,"active":true}"#),
        Err(Unreadable::Shape(Mismatch::new("a key that Account does not have"))),
    );
    // A mismatch names the field as the type does.
    assert_eq!(
        from_str::<Account>(r#"{"active":true}"#),
        Err(Unreadable::Shape(Mismatch::new("missing field").in_field("user_id"))),
    );
    let token = Token { kind: "a".into() };
    assert_eq!(to_string(&token), r#"{"type":"a"}"#);
    assert_eq!(from_str::<Token>(r#"{"type":"a"}"#), Ok(token));
}

#[test]
fn an_enum_with_data_is_written_and_read_back() {
    for (shape, text) in [
        (Shape::Dot, r#""Dot""#),
        (Shape::Circle(1.5), r#"{"Circle":1.5}"#),
        (Shape::Line((1.0, 2.0)), r#"{"Line":[1,2]}"#),
        (Shape::Rect { width: 1.0, height: Some(2.0) }, r#"{"Rect":{"width":1,"Height":2}}"#),
        (Shape::Group(vec![Shape::Dot, Shape::Circle(2.0)]), r#"{"Group":["Dot",{"Circle":2}]}"#),
    ] {
        assert_eq!(to_string(&shape), text);
        assert_eq!(from_str::<Shape>(text), Ok(shape), "{text}");
    }
    assert_eq!(from_str::<Shape>(r#"{"Rect":{"width":1}}"#), Ok(Shape::Rect { width: 1.0, height: None }));
    for (reply, text) in [
        (Reply::Empty, r#""Empty""#),
        (Reply::Count(3), r#"{"Count":3}"#),
        (Reply::Named { first_name: "Al".into() }, r#"{"Named":{"firstName":"Al"}}"#),
    ] {
        assert_eq!(to_string(&reply), text);
        assert_eq!(from_str::<Reply>(text), Ok(reply), "{text}");
    }
}

#[test]
fn an_enum_refuses_other_shapes() {
    for (text, why, field) in [
        ("1", "not a variant of Shape", None),
        ("{}", "not a variant of Shape", None),
        (r#""Circle""#, "not a variant of Shape", None),
        (r#"{"Dot":null}"#, "not a variant of Shape", None),
        (r#"{"secret":1}"#, "not a variant of Shape", None),
        (r#"{"Circle":1,"Line":[1,2]}"#, "not a variant of Shape", None),
        (r#"{"Circle":"1"}"#, "expected a number", None),
        (r#"{"Rect":1}"#, "expected an object for Shape::Rect", None),
        (r#"{"Rect":{"width":1,"secret":2}}"#, "a key that Shape::Rect does not have", None),
        (r#"{"Rect":{}}"#, "missing field", Some("width")),
        (r#"{"Rect":{"width":1,"Height":"2"}}"#, "expected a number", Some("height")),
    ] {
        assert_eq!(from_str::<Shape>(text), Err(Unreadable::Shape(Mismatch { why, field })), "{text}");
    }
}

fn pin() -> Pin {
    Pin { label: "Elm".into(), at: (1.5, -2.0), count: 3, note: None, kind: Kind::Park }
}

#[test]
fn a_record_writes_its_fields_in_order_and_reads_them_back() {
    let text = to_string(&pin());
    assert_eq!(text, r#"{"label":"Elm","at":[1.5,-2],"count":3,"note":null,"kind":"Park"}"#);
    assert_eq!(from_str::<Pin>(&text), Ok(pin()));
    // An Option field may be left out; nothing else may.
    let short = r#"{"label":"Elm","at":[1.5,-2],"count":3,"kind":"Park"}"#;
    assert_eq!(from_str::<Pin>(short), Ok(pin()));
    let noted = Pin { note: Some("open late".into()), ..pin() };
    assert_eq!(from_str::<Pin>(&to_string(&noted)), Ok(noted));
    assert_eq!(from_str::<Vec<Kind>>(r#"["Cafe","Park"]"#), Ok(vec![Kind::Cafe, Kind::Park]));
}

#[test]
fn records_read_back_only_their_own_shape() {
    let shape = |text: &str| match from_str::<Pin>(text) {
        Err(Unreadable::Shape(mismatch)) => mismatch.why,
        other => panic!("{text} read as {other:?}"),
    };
    assert_eq!(shape(r#"{"label":"Elm","at":[1.5,-2],"count":3,"kind":"Park","extra":1}"#), "a key that Pin does not have");
    // The key is named even when another is missing or null.
    assert_eq!(
        from_str::<RequiredValue>(r#"{"extra":null}"#),
        Err(Unreadable::Shape(Mismatch::new("a key that RequiredValue does not have"))),
    );
    assert_eq!(
        from_str::<OptionalValue>(r#"{"value":null,"extra":1}"#),
        Err(Unreadable::Shape(Mismatch::new("a key that OptionalValue does not have"))),
    );
    assert_eq!(shape(r#"{"at":[1.5,-2],"count":3,"kind":"Park"}"#), "missing field");
    assert_eq!(shape(r#"{"label":"Elm","at":[1.5],"count":3,"kind":"Park"}"#), "expected an array of 2");
    assert_eq!(shape(r#"{"label":"Elm","at":[1.5,-2,0],"count":3,"kind":"Park"}"#), "expected an array of 2");
    assert_eq!(shape(r#"{"label":"Elm","at":[1.5,-2],"count":3.5,"kind":"Park"}"#), "not a whole number that fits u32");
    assert_eq!(shape(r#"{"label":"Elm","at":[1.5,-2],"count":-1,"kind":"Park"}"#), "not a whole number that fits u32");
    assert_eq!(shape(r#"{"label":"Elm","at":[1.5,-2],"count":3,"kind":"park"}"#), "not a variant of Kind");
    assert_eq!(shape(r#"[]"#), "expected an object for Pin");
    assert!(matches!(from_str::<Pin>(r#"{"label":}"#), Err(Unreadable::Text(_))));

    let n = Value::Number;
    assert_eq!(u8::from_value(&n(255.0)), Ok(255));
    assert!(u8::from_value(&n(256.0)).is_err());
    assert_eq!(i64::from_value(&n(-9_007_199_254_740_992.0)), Ok(-9_007_199_254_740_992));
    assert!(u64::from_value(&n(9_007_199_254_740_994.0)).is_err(), "an integer past 2^53 was rounded");
    assert!(i32::from_value(&n(0.5)).is_err());
    assert_eq!(Option::<u8>::from_value(&Value::Null), Ok(None));
}

#[test]
fn missing_keys_are_not_explicit_null() {
    let missing = |field| Unreadable::Shape(Mismatch::new("missing field").in_field(field));
    assert_eq!(from_str::<RequiredValue>("{}"), Err(missing("value")));
    assert_eq!(
        from_str::<RequiredValue>(r#"{"value":null}"#),
        Ok(RequiredValue { value: Value::Null }),
    );
    assert_eq!(
        from_str::<RequiredValue>(r#"{"value":1}"#),
        Ok(RequiredValue { value: Value::Number(1.0) }),
    );

    assert_eq!(from_str::<RequiredUnit>("{}"), Err(missing("unit")));
    assert_eq!(
        from_str::<RequiredUnit>(r#"{"unit":null}"#),
        Ok(RequiredUnit { unit: () }),
    );
    assert_eq!(
        from_str::<RequiredUnit>(r#"{"unit":1}"#),
        Err(Unreadable::Shape(Mismatch::new("expected null").in_field("unit"))),
    );

    assert_eq!(from_str::<OptionalValue>("{}"), Ok(OptionalValue { value: None }));
    assert_eq!(
        from_str::<OptionalValue>(r#"{"value":null}"#),
        Ok(OptionalValue { value: None }),
    );
    assert_eq!(
        from_str::<OptionalValue>(r#"{"value":1}"#),
        Ok(OptionalValue { value: Some(Value::Number(1.0)) }),
    );
}

#[test]
fn a_mismatch_names_the_innermost_field() {
    for (text, why, field) in [
        (r#"{"latitude":1}"#, "missing field", Some("panels")),
        (r#"{"latitude":"1","panels":[]}"#, "expected a number", Some("latitude")),
        (r#"{"latitude":1,"panels":[],"albedo":"1"}"#, "expected a number", Some("albedo")),
        (r#"{"latitude":1,"panels":[1]}"#, "expected an object for Panel", Some("panels")),
        // The field of the record inside, not the one that holds it.
        (r#"{"latitude":1,"panels":[{"tilt":1,"azimuth":2},{"tilt":1}]}"#, "missing field", Some("azimuth")),
        (r#"{"latitude":1,"panels":[{"tilt":"1","azimuth":2}]}"#, "expected a number", Some("tilt")),
        (r#"{"latitude":1,"panels":[],"spare":{"tilt":1}}"#, "missing field", Some("azimuth")),
        // The whole value has no field.
        ("[]", "expected an object for Site", None),
    ] {
        assert_eq!(from_str::<Site>(text), Err(Unreadable::Shape(Mismatch { why, field })), "{text}");
    }
}

#[test]
fn a_mismatch_holds_nothing_from_the_text() {
    // An unknown key is not named, only the field whose record has it.
    for (text, why, field) in [
        (r#"{"latitude":1,"panels":[],"secret":1}"#, "a key that Site does not have", None),
        (r#"{"latitude":1,"panels":[{"tilt":1,"azimuth":2,"secret":3}]}"#, "a key that Panel does not have", Some("panels")),
        (r#"{"latitude":"secret","panels":[]}"#, "expected a number", Some("latitude")),
    ] {
        let error = from_str::<Site>(text).unwrap_err();
        assert_eq!(error, Unreadable::Shape(Mismatch { why, field }), "{text}");
        assert!(!format!("{error:?}").contains("secret"), "{error:?}");
    }
}
