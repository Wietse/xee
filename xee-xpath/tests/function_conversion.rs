//! The function conversion rules (XPath 3.1 §3.1.5.2) on an argument and
//! on a result, where the value atomizes to nothing or is an array or a
//! map.

use std::sync::Arc;

use xee_xpath::{
    context::NodeTypedValueProvider,
    error::{ErrorValue, ValueResult},
    Atomic, Documents, Item, Queries, Query,
};
use xot::Xot;

/// Every node has an empty typed value, as a nilled element has.
struct EmptyTypedValue;

impl NodeTypedValueProvider for EmptyTypedValue {
    fn typed_value(&self, _xot: &Xot, _node: xot::Node) -> ValueResult<Option<Vec<Atomic>>> {
        Ok(Some(Vec::new()))
    }
}

fn run(xpath: &str, empty_nodes: bool) -> Result<bool, ErrorValue> {
    let mut documents = Documents::new();
    let handle = documents
        .add_string_without_uri("<doc><n>9</n><n>10</n></doc>")
        .unwrap();
    let context_item: Item = documents.document_node(handle).unwrap().into();
    let queries = Queries::default();
    let query = queries
        .one(xpath, |_, item| Ok(item.to_atomic()?.try_into()?))
        .map_err(|error| error.error)?;
    query
        .execute_build_context(&mut documents, move |builder| {
            builder.context_item(context_item);
            if empty_nodes {
                builder.typed_value_provider(Arc::new(EmptyTypedValue));
            }
        })
        .map_err(|error| error.error)
}

/// The argument is atomized before its items are counted, so the function
/// is given the empty sequence and not the argument.
#[test]
fn a_value_that_atomizes_to_nothing_is_the_empty_sequence() {
    for xpath in [
        "function($v as xs:decimal?) { empty($v) }(/doc/n[1])",
        "function($v as xs:decimal*) { empty($v) }(/doc/n)",
        "function($v as xs:anyAtomicType?) { count($v) }(/doc/n[1]) eq 0",
        "let $n := /doc/n[1] return empty(function() as xs:decimal? { $n }())",
        // More than one item, none of which has a value.
        "function($v as xs:decimal?) { empty($v) }(/doc/n)",
        "function($v as xs:integer?) { empty($v) }([])",
        "function($v as xs:integer?) { empty($v) }([[], ()])",
        "empty(function() as xs:integer? { [] }())",
    ] {
        assert_eq!(run(xpath, true), Ok(true), "{xpath}");
    }
}

#[test]
fn a_value_that_atomizes_to_nothing_is_not_one_or_more() {
    for xpath in [
        "function($v as xs:decimal+) { true() }(/doc/n)",
        "function($v as xs:decimal) { true() }(/doc/n[1])",
        "let $n := /doc/n return exists(function() as xs:decimal+ { $n }())",
        "function($v as xs:integer+) { true() }([])",
        "exists(function() as xs:integer+ { [] }())",
    ] {
        assert_eq!(run(xpath, true), Err(ErrorValue::XPTY0004), "{xpath}");
    }
    assert_eq!(run("[] instance of xs:integer+", true), Ok(false));
}

/// What has a value is converted as before.
#[test]
fn a_value_is_atomized_and_cast_under_each_occurrence() {
    for xpath in [
        "function($a as xs:decimal, $b as xs:decimal) { $a lt $b }(/doc/n[1], /doc/n[2])",
        "function($a as xs:decimal?, $b as xs:decimal?) { $a lt $b }(/doc/n[1], /doc/n[2])",
        "function($v as xs:decimal+) { $v[1] lt $v[2] }(/doc/n)",
        "function($v as xs:integer+) { count($v) eq 2 }([1, 2])",
        "function($v as xs:integer?) { $v eq 1 }([1])",
    ] {
        assert_eq!(run(xpath, false), Ok(true), "{xpath}");
    }
}

/// The conversions are of a sequence of an atomic type and of a function
/// test. An array's members and a map's entries are neither atomized, cast
/// nor promoted, so one that is not of the type is an error, and not a
/// value the function is given unconverted.
#[test]
fn the_members_of_an_array_and_the_entries_of_a_map_are_not_converted() {
    let untyped = "xs:untypedAtomic('9')";
    for xpath in [
        format!("function($a as array(xs:decimal)) {{ true() }}([{untyped}])"),
        format!("function($a as array(xs:decimal)*) {{ true() }}(([1], [{untyped}]))"),
        format!("function($a as array(array(xs:decimal))) {{ true() }}([[{untyped}]])"),
        "function($a as array(xs:decimal)) { true() }([/doc/n[1]])".to_owned(),
        "function($a as array(xs:untypedAtomic)) { true() }([/doc/n[1]])".to_owned(),
        "function($a as array(xs:integer)) { true() }([(1, 2)])".to_owned(),
        "function($a as array(xs:integer?)) { true() }([(1, 2)])".to_owned(),
        "function($a as array(xs:integer+)) { true() }([()])".to_owned(),
        "function($a as array(empty-sequence())) { true() }([1])".to_owned(),
        "function($a as array(xs:double)) { true() }([1])".to_owned(),
        "function($a as array(xs:string)) { true() }([xs:anyURI('u')])".to_owned(),
        format!(
            "function($m as map(xs:string, xs:decimal)) {{ true() }}(map {{ 'a': {untyped} }})"
        ),
        format!("function($m as map(xs:decimal, item())) {{ true() }}(map {{ {untyped}: 1 }})"),
        format!("exists(function() as array(xs:decimal) {{ [{untyped}] }}())"),
        "function($a as array(xs:integer)) { true() }([abs#1])".to_owned(),
        "function($a as array(node())) { true() }([1])".to_owned(),
        "function($a as array(node())) { true() }([abs#1])".to_owned(),
        "function($a as array(xs:integer)) { true() }([1, 's'])".to_owned(),
        "function($m as map(xs:string, xs:integer)) { true() }(map { 'a': 1, 'b': 's' })"
            .to_owned(),
        "function($a as array(xs:integer)) { true() }([()])".to_owned(),
        "function($a as array(function(xs:string) as xs:string)) { true() }([concat#2])".to_owned(),
    ] {
        assert_eq!(run(&xpath, false), Err(ErrorValue::XPTY0004), "{xpath}");
    }
}

#[test]
fn a_member_of_the_type_or_one_derived_from_it_is_matched() {
    for xpath in [
        "function($a as array(xs:decimal)) { $a(1) lt $a(2) }([9, 10])",
        "function($a as array(xs:decimal+)) { count($a(1)) eq 2 }([(1, 2.5)])",
        "function($a as array(xs:decimal?)) { empty($a(1)) }([()])",
        "function($a as array(xs:anyAtomicType)) { true() }([xs:untypedAtomic('9')])",
        "function($a as array(element(n))) { true() }([/doc/n[1]])",
        "function($a as array(item()*)) { count($a(1)) eq 2 }([/doc/n])",
        "function($a as array(xs:integer)) { array:size($a) eq 0 }([])",
        "function($m as map(xs:string, xs:decimal)) { $m('a') eq 1 }(map { 'a': 1 })",
        "function($m as map(xs:anyAtomicType, xs:integer*)) { true() }(map { 1: (), 'b': (1, 2) })",
        "function($a as array(function(xs:integer) as xs:integer)) { $a(1)(3) eq 3 }\
         ([function($i as xs:integer) as xs:integer { $i }])",
        "function($a as array(xs:numeric)) { $a(1) eq 5 }([5])",
        // A function in an array is held to its number of parameters, as
        // an argument that is a function is: its signature says too little
        // for a built-in of `xs:numeric` and for a partial application.
        "function($a as array(function(xs:integer) as xs:numeric?)) { $a(1)(-3) eq 3 }([abs#1])",
        "function($a as array(function(xs:string) as xs:boolean)) { $a(1)('ab') }\
         ([contains(?, 'a')])",
        "function($m as map(xs:string, function(xs:string) as xs:string)) { $m?u('ab') eq 'abx' }\
         (map { 'u': concat(?, 'x') })",
        "not([name#1] instance of array(function(xs:integer) as xs:integer))",
        "function($a as array(empty-sequence())) { true() }([()])",
        "[1] instance of array(xs:decimal)",
        "not(1 instance of map(*))",
        "not([] instance of map(*))",
        "not(map {} instance of array(*))",
        "not([1] instance of array(xs:string))",
        "not([/doc/n[1]] instance of array(xs:untypedAtomic))",
        "map { 'a': 1 } instance of map(xs:string, xs:integer)",
        "not(map { 'a': 1 } instance of map(xs:integer, xs:integer))",
    ] {
        assert_eq!(run(xpath, false), Ok(true), "{xpath}");
    }
}
