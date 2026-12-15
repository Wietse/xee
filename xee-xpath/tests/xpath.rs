use insta::assert_debug_snapshot;
use xee_xpath::{context::Variables, error, Atomic, Item, Sequence};

mod common;

use common::{assert_nodes, run, run_with_variables, run_xml, run_xml_default_ns, run_xml_with_ns};

#[test]
fn test_compile_add() {
    assert_debug_snapshot!(run("1 + 2"));
}

#[test]
fn test_nested() {
    assert_debug_snapshot!(run("1 + (8 - 2)"));
}

#[test]
fn test_arith_empty_sequence_left() {
    assert_debug_snapshot!(run("() + 1"));
}

#[test]
fn test_arith_empty_sequence_right() {
    assert_debug_snapshot!(run("1 + ()"));
}

#[test]
fn test_comma() {
    assert_debug_snapshot!(run("1, 2"));
}

#[test]
fn test_empty_sequence() {
    assert_debug_snapshot!(run("()"));
}

#[test]
fn test_comma_squences() {
    assert_debug_snapshot!(run("(1, 2), (3, 4)"));
}

#[test]
fn test_let() {
    assert_debug_snapshot!(run("let $x := 1 return $x + 2"));
}

#[test]
fn test_let_nested() {
    assert_debug_snapshot!(run("let $x := 1, $y := $x + 3 return $y + 5"));
}

#[test]
fn test_let_on_right_side() {
    assert_debug_snapshot!(run("1 + (let $x := 2 return $x + 10)"));
}

#[test]
fn test_if() {
    assert_debug_snapshot!(run("if (1) then 2 else 3"));
}

#[test]
fn test_if_false() {
    assert_debug_snapshot!(run("if (0) then 2 else 3"));
}

#[test]
fn test_if_with_let_true() {
    assert_debug_snapshot!(run(
        "if (1) then (let $x := 2 return $x) else (let $x := 3 return $x)"
    ));
}

#[test]
fn test_if_with_let_false() {
    assert_debug_snapshot!(run(
        "if (0) then (let $x := 2 return $x) else (let $x := 3 return $x)"
    ));
}

#[test]
fn test_value_eq_true() {
    assert_debug_snapshot!(run("1 eq 1"));
}

#[test]
fn test_value_eq_false() {
    assert_debug_snapshot!(run("1 eq 2"));
}

#[test]
fn test_value_ne_true() {
    assert_debug_snapshot!(run("1 ne 2"));
}

#[test]
fn test_value_ne_false() {
    assert_debug_snapshot!(run("1 ne 1"));
}

#[test]
fn test_value_lt_true() {
    assert_debug_snapshot!(run("1 lt 2"));
}

#[test]
fn test_value_lt_false() {
    assert_debug_snapshot!(run("2 lt 1"));
}

#[test]
fn test_inline_function_without_args() {
    assert_debug_snapshot!(run("function() { 5 } ()"));
}

#[test]
fn test_inline_function_with_single_arg() {
    assert_debug_snapshot!(run("function($x) { $x + 5 } (3)"));
}

#[test]
fn test_inline_function_with_multiple_args() {
    assert_debug_snapshot!(run("function($x, $y) { $x + $y } (3, 5)"));
}

#[test]
fn test_function_nested() {
    assert_debug_snapshot!(run("function($x) { function($y) { $y + 2 }($x + 1) } (5)"));
}

#[test]
fn test_function_closure() {
    assert_debug_snapshot!(run(
        "function() { let $x := 3 return function() { $x + 2 } }()()"
    ));
}

#[test]
fn test_function_closure_with_multiple_variables() {
    assert_debug_snapshot!(run(
        "function() { let $x := 3, $y := 1 return function() { $x - $y } }()()"
    ));
}

#[test]
fn test_function_closure_with_multiple_variables_arguments() {
    assert_debug_snapshot!(run(
        "function() { let $x := 3 return function($y) { $x - $y } }()(1)"
    ));
}

#[test]
fn test_function_closure_nested() {
    assert_debug_snapshot!(run(
            "function() { let $x := 3 return function() { let $y := 4 return function() { $x + $y }} }()()()"
        ));
}

#[test]
fn test_static_function_call() {
    assert_debug_snapshot!(run("my_function(5, 2)"));
}

#[test]
fn test_named_function_ref_call() {
    assert_debug_snapshot!(run("my_function#2(5, 2)"));
}

#[test]
fn test_static_call_with_placeholders() {
    assert_debug_snapshot!(run("my_function(?, 2)(5)"));
}

#[test]
fn test_inline_function_with_args_placeholdered() {
    assert_debug_snapshot!(run("function($x, $y) { $x - $y } ( ?, 3 ) (5)"));
}

#[test]
fn test_inline_function_with_args_placeholdered2() {
    assert_debug_snapshot!(run("function($x, $y) { $x - $y } ( ?, 3 ) (?) (5)"));
}

#[test]
fn test_inline_function_call_with_let() {
    assert_debug_snapshot!(run(
        "function($x, $y) { $x + $y }(let $a := 1 return $a, let $b := 2 return $b)"
    ));
}

#[test]
fn test_inline_function_call_with_let2() {
    assert_debug_snapshot!(run(
        "let $a := 1 return function($x, $y) { $x + $y }($a, let $b := 2 return $b)"
    ));
}

#[test]
fn test_range() {
    assert_debug_snapshot!(run("1 to 5"));
}

#[test]
fn test_range_greater() {
    assert_debug_snapshot!(run("5 to 1"));
}

#[test]
fn test_range_equal() {
    assert_debug_snapshot!(run("1 to 1"));
}

#[test]
fn test_range_combine_consecutive() {
    assert_debug_snapshot!(run("(1 to 5, 6 to 10)"));
}

#[test]
fn test_range_combine_non_consecutive() {
    assert_debug_snapshot!(run("(1 to 5, 7 to 10)"));
}

// Two ranges are merged into one only where the second continues the
// first. A comma keeps its operands in order (XPath 3.1 3.4.1), so
// `(4 to 6, 1 to 3)` is 4, 5, 6, 1, 2, 3, not the range 1 to 6.
#[test]
fn test_range_concat_keeps_order() {
    fn first_string(src: &str) -> String {
        let sequence = run(src).unwrap();
        let item = sequence.iter().next().unwrap();
        item.to_atomic().unwrap().to_string().unwrap()
    }
    assert_eq!(
        first_string("string-join((4 to 6, 1 to 3) ! string(), ' ')"),
        "4 5 6 1 2 3"
    );
    assert_eq!(first_string("string((6 to 10, 1 to 5)[1])"), "6");
    // overlapping and contained ranges keep every item too
    assert_eq!(
        first_string("string-join((1 to 5, 3 to 7) ! string(), ' ')"),
        "1 2 3 4 5 3 4 5 6 7"
    );
    assert_eq!(
        first_string("string-join((1 to 5, 2 to 3) ! string(), ' ')"),
        "1 2 3 4 5 2 3"
    );
}

#[test]
fn test_for_loop() {
    assert_debug_snapshot!(run("for $x in 1 to 5 return $x + 2"));
}

#[test]
fn test_nested_for_loop() {
    assert_debug_snapshot!(run("for $i in (10, 20, 30), $j in (1, 2) return $i + $j"));
}

#[test]
fn test_nested_for_loop_variable_scope() {
    assert_debug_snapshot!(run(
        "for $i in (10, 20), $j in ($i + 1, $i + 2) return $i + $j"
    ));
}

#[test]
fn test_simple_map() {
    assert_debug_snapshot!(run("(1, 2) ! (. + 1)"));
}

#[test]
fn test_simple_map_sequence() {
    assert_debug_snapshot!(run("(1, 2) ! (., 0)"));
}

#[test]
fn test_simple_map_single() {
    assert_debug_snapshot!(run("1 ! (. , 0)"));
}

#[test]
fn test_simple_map_multiple_steps() {
    assert_debug_snapshot!(run("(1, 2) ! (. + 1) ! (. + 2)"));
}

#[test]
fn test_simple_map_multiple_steps2() {
    assert_debug_snapshot!(run("(1, 2) ! (. + 1) ! (. + 2) ! (. + 3)"));
}

#[test]
fn test_simple_map_position() {
    assert_debug_snapshot!(run("(4, 5, 6) ! (fn:position())"));
}

#[test]
fn test_simple_map_last() {
    assert_debug_snapshot!(run("(4, 5, 6) ! (fn:last())"));
}

#[test]
fn test_some_quantifier_expr_true() {
    assert_debug_snapshot!(run("some $x in (1, 2, 3) satisfies $x eq 2"));
}

#[test]
fn test_some_quantifier_expr_false() {
    assert_debug_snapshot!(run("some $x in (1, 2, 3) satisfies $x eq 5"));
}

#[test]
fn test_nested_some_quantifier_expr_true() {
    assert_debug_snapshot!(run("some $x in (1, 2, 3), $y in (2, 3) satisfies $x gt $y"));
}

#[test]
fn test_every_quantifier_expr_true() {
    assert_debug_snapshot!(run("every $x in (1, 2, 3) satisfies $x lt 5"));
}

#[test]
fn test_every_quantifier_expr_false() {
    assert_debug_snapshot!(run("every $x in (1, 2, 3) satisfies $x gt 2"));
}

#[test]
fn test_every_quantifier_nested_true() {
    assert_debug_snapshot!(run(
        "every $x in (2, 3, 4), $y in (0, 1) satisfies $x gt $y"
    ));
}

#[test]
fn test_every_quantifier_nested_false() {
    assert_debug_snapshot!(run(
        "every $x in (2, 3, 4), $y in (1, 2) satisfies $x gt $y"
    ));
}

#[test]
fn test_some_quantifier_empty_sequence() {
    assert_debug_snapshot!(run("some $x in () satisfies $x eq 5"));
}

#[test]
fn test_every_quantifier_empty_sequence() {
    assert_debug_snapshot!(run("every $x in () satisfies $x eq 5"));
}

#[test]
fn test_predicate() {
    assert_debug_snapshot!(run("(1, 2, 3)[. ge 2]"));
}

#[test]
fn test_predicate_empty_sequence() {
    assert_debug_snapshot!(run("() [. ge 1]"));
}

#[test]
fn test_predicate_multiple() {
    assert_debug_snapshot!(run("(1, 2, 3)[. ge 2][. ge 3]"));
}

#[test]
fn test_comma_simple_map() {
    assert_debug_snapshot!(run("(1, 2), (3, 4) ! (. + 1)"));
}

#[test]
fn test_comma_simple_map2() {
    assert_debug_snapshot!(run("(1, 2), (3, 4), (5, 6) ! (. + 1)"));
}

#[test]
fn test_simple_map_empty_sequence() {
    assert_debug_snapshot!(run("() ! (. + 1)"));
}

#[test]
fn test_predicate_index() {
    assert_debug_snapshot!(run("(1, 2, 3)[2]"));
}

#[test]
fn test_predicate_index2() {
    assert_debug_snapshot!(run("(1, 2, 3)[2] + (4, 5)[1]"));
}

#[test]
fn test_predicate_index_all() {
    assert_debug_snapshot!(run("(1, 2, 3)[fn:position()]"));
}

#[test]
fn test_predicate_index_not_whole_number() {
    // since no position matches, we should get the empty sequence
    assert_debug_snapshot!(run("(1, 2, 3)[2.5]"));
}

#[test]
fn test_sequence_predicate() {
    // this should succeed, as IsNumeric sees the sequence as non-numeric.
    // We create the sequence with (2, 3)[. > 2] to ensure it's indeed a
    // sequence underneath, and not atomic. The sequence of a single value
    // is interpreted as boolean and thus we see the full sequence
    assert_debug_snapshot!(run("(1, 2, 3)[(2, 3)[. > 2]]"));
}

#[test]
fn test_sequence_predicate_sequence_too_long() {
    // this should fail: 2, 3 is not a numeric nor an effective boolean value
    assert_debug_snapshot!(run("(1, 2, 3)[(2, 3)]"));
}

#[test]
fn test_sequence_predicate_sequence_empty() {
    // the empty sequence is an effective boolean of false, so we should
    // get the result of the empty sequence
    assert_debug_snapshot!(run("(1, 2, 3)[()]"));
}

#[test]
fn test_child_axis_step1() -> error::Result<()> {
    assert_nodes(r#"<doc><a/><b/></doc>"#, "doc/*", |xot, root| {
        let doc_el = xot.document_element(root).unwrap();
        let a = xot.first_child(doc_el).unwrap();
        let b = xot.next_sibling(a).unwrap();
        vec![a, b]
    })
}

#[test]
fn test_child_axis_step2() -> error::Result<()> {
    assert_nodes(r#"<doc><a/><b/></doc>"#, "doc/a", |xot, root| {
        let doc_el = xot.document_element(root).unwrap();
        let a = xot.first_child(doc_el).unwrap();
        vec![a]
    })
}

#[test]
fn test_step_with_predicate() -> error::Result<()> {
    assert_nodes(
        r#"<doc><a/><b/></doc>"#,
        "doc/*[fn:position() eq 2]",
        |xot, root| {
            let doc_el = xot.document_element(root).unwrap();
            let a = xot.first_child(doc_el).unwrap();
            let b = xot.next_sibling(a).unwrap();
            vec![b]
        },
    )
}

#[test]
fn test_descendant_axis_step() -> error::Result<()> {
    assert_nodes(
        r#"<doc><a/><b><c/></b></doc>"#,
        "descendant::*",
        |xot, root| {
            let doc_el = xot.document_element(root).unwrap();
            let a = xot.first_child(doc_el).unwrap();
            let b = xot.next_sibling(a).unwrap();
            let c = xot.first_child(b).unwrap();
            vec![doc_el, a, b, c]
        },
    )
}

#[test]
fn test_descendant_axis_position() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "descendant::* / fn:position()"
    ));
}

#[test]
fn test_descendant_axis_step2() -> error::Result<()> {
    assert_nodes(
        r#"<doc><a><c/></a><b/></doc>"#,
        "descendant::*",
        |xot, root| {
            let doc_el = xot.document_element(root).unwrap();
            let a = xot.first_child(doc_el).unwrap();
            let b = xot.next_sibling(a).unwrap();
            let c = xot.first_child(a).unwrap();
            vec![doc_el, a, c, b]
        },
    )
}

#[test]
fn test_comma_nodes() -> error::Result<()> {
    assert_nodes(r#"<doc><a/><b/></doc>"#, "doc/b, doc/a", |xot, root| {
        let doc_el = xot.document_element(root).unwrap();
        let a = xot.first_child(doc_el).unwrap();
        let b = xot.next_sibling(a).unwrap();
        vec![b, a]
    })
}

#[test]
fn test_union() -> error::Result<()> {
    assert_nodes(
        r#"<doc><a/><b/><c/></doc>"#,
        "doc/c | doc/a | doc/b | doc/a",
        |xot, root| {
            let doc_el = xot.document_element(root).unwrap();
            let a = xot.first_child(doc_el).unwrap();
            let b = xot.next_sibling(a).unwrap();
            let c = xot.next_sibling(b).unwrap();
            vec![a, b, c]
        },
    )
}

#[test]
fn test_default_position() {
    assert_debug_snapshot!(run_xml("<doc/>", "fn:position()"));
}

#[test]
fn test_default_position_no_context() {
    assert_debug_snapshot!(run("fn:position()"));
}

#[test]
fn test_default_last() {
    assert_debug_snapshot!(run_xml("<doc/>", "fn:last()"));
}

#[test]
fn test_default_last_no_context() {
    assert_debug_snapshot!(run("fn:last()"));
}

#[test]
fn test_position_closure() {
    assert_debug_snapshot!(run("(3, 4) ! (let $p := fn:position#0 return $p())"));
}

#[test]
fn test_simple_string() {
    assert_debug_snapshot!(run("'hello'"));
}

#[test]
fn test_simple_string_concat() {
    assert_debug_snapshot!(run("'hello' || 'world'"));
}

#[test]
fn test_string_compare_eq_true() {
    assert_debug_snapshot!(run("'hello' eq 'hello'"));
}

#[test]
fn test_string_compare_eq_false() {
    assert_debug_snapshot!(run("'hello' eq 'world'"));
}

#[test]
fn test_local_name_element() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "descendant::* / fn:local-name()"
    ));
}

#[test]
fn test_local_name_empty() {
    assert_debug_snapshot!(run("fn:local-name(())"));
}

#[test]
fn test_namespace_uri_element() {
    assert_debug_snapshot!(run_xml(
        r#"<doc xmlns="http://example.com/" xmlns:e="http://example.com/e"><a/><b><e:c/></b></doc>"#,
        "descendant::* / fn:namespace-uri()"
    ));
}

#[test]
fn test_count() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "fn:count(descendant::*)"
    ));
}

#[test]
fn test_fn_root() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "doc/a / fn:root() / doc / fn:local-name()"
    ));
}

#[test]
fn test_fn_root_explicit() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "fn:root(doc/a) / doc / b / fn:local-name()"
    ));
}

#[test]
fn test_fn_root_absent() {
    assert_debug_snapshot!(run("fn:root()"));
}

#[test]
fn test_fn_root_implicit() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "/doc/a / fn:local-name()"
    ));
}

#[test]
fn test_fn_double_slash_root_implicit() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "//a / fn:local-name()"
    ));
}

#[test]
fn test_fn_namespace_default() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/><b><c/></b></doc>"#,
        "descendant::* / local-name()"
    ));
}

#[test]
fn test_element_namespace_wrong() {
    // we expect no match, as doc is in a namespace and the default is None
    assert_debug_snapshot!(run_xml(
        r#"<doc xmlns="http://example.com"><a/></doc>"#,
        "doc / local-name()",
    ));
}

#[test]
fn test_element_namespace_default() {
    // here we set the default element namespace for xpath expressions
    assert_debug_snapshot!(run_xml_default_ns(
        r#"<doc xmlns="http://example.com"><a/></doc>"#,
        "doc / local-name()",
        "http://example.com"
    ));
}

#[test]
fn test_attribute_namespace_no_default() {
    // here we set the default element namespace for xpath expressions
    assert_debug_snapshot!(run_xml_default_ns(
        r#"<doc xmlns="http://example.com" a="hello"/>"#,
        "doc / @a / local-name()",
        "http://example.com"
    ));
}

#[test]
fn test_string_document_node() {
    assert_debug_snapshot!(run_xml(r#"<doc><a>A</a><b>B</b></doc>"#, "string(doc)"));
}

#[test]
fn test_string_element_node() {
    assert_debug_snapshot!(run_xml(r#"<doc><a>A</a><b>B</b></doc>"#, "string(doc/a)"));
}

#[test]
fn test_string_integer() {
    assert_debug_snapshot!(run("fn:string(1)"));
}

#[test]
fn test_atomize() {
    assert_debug_snapshot!(run("(1) eq (1)"));
}

#[test]
fn test_atomize_xml_eq_true() {
    assert_debug_snapshot!(run_xml(r#"<doc><a>A</a><b>A</b></doc>"#, "doc/a eq doc/b",));
}

#[test]
fn test_atomize_xml_eq_false() {
    assert_debug_snapshot!(run_xml(r#"<doc><a>A</a><b>B</b></doc>"#, "doc/a eq doc/b",));
}

#[test]
fn test_atomize_xml_attribute_eq_true() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a f="FOO"/><b f="FOO"/></doc>"#,
        "doc/a/@f eq doc/b/@f",
    ));
}

#[test]
fn test_atomize_xml_attribute_eq_false() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a f="FOO"/><b f="BAR"/></doc>"#,
        "doc/a/@f eq doc/b/@f",
    ));
}

#[test]
fn test_atomize_xml_attribute_present() {
    assert_debug_snapshot!(run_xml(r#"<doc><a f="FOO"/></doc>"#, "doc/a/@f eq 'FOO'",));
}

#[test]
fn test_atomize_xml_attribute_missing() {
    assert_debug_snapshot!(run_xml(r#"<doc><a/></doc>"#, "doc/a/@f eq 'FOO'",));
}

#[test]
fn test_attribute_predicate() -> error::Result<()> {
    assert_nodes(
        r#"<doc><a/><b foo="FOO"/><c/></doc>"#,
        "//*[@foo eq 'FOO']",
        |xot, root| {
            let doc_el = xot.document_element(root).unwrap();
            let a = xot.first_child(doc_el).unwrap();
            let b = xot.next_sibling(a).unwrap();
            vec![b]
        },
    )
}

#[test]
fn test_external_variable() {
    let item: Item = "FOO".into();
    let sequence: Sequence = item.into();
    assert_debug_snapshot!(run_with_variables(
        "$foo",
        Variables::from([(
            xot::xmlname::OwnedName::new("foo".to_string(), "".to_string(), "".to_string()),
            sequence
        )]),
    ))
}

#[test]
fn test_external_variables() {
    assert_debug_snapshot!(run_with_variables(
        "$foo + $bar",
        Variables::from([
            (
                xot::xmlname::OwnedName::new("foo".to_string(), "".to_string(), "".to_string()),
                Item::from(Atomic::from(1i64)).into()
            ),
            (
                xot::xmlname::OwnedName::new("bar".to_string(), "".to_string(), "".to_string()),
                Item::from(Atomic::from(2i64)).into()
            )
        ])
    ))
}

#[test]
fn test_absent_context() {
    assert_debug_snapshot!(run("."));
}

// This results in a type error, because the context is absent and no
// operations with absent are permitted. This is not ideal - better would
// be if the access to . already resulted in a XPDY0002 error. But
// . is compiled away and no function call takes place (unlike for fn:position
// fn:last), so we don't get an error at that level.
#[test]
fn test_absent_context_with_operation() {
    assert_debug_snapshot!(run(". + 1"));
}

// Same problem as before, type error instead of XPDY0002 error
#[test]
fn test_default_position_with_operation() {
    assert_debug_snapshot!(run("fn:position() + 1"));
}

#[test]
fn test_string_compare_general_eq_true() {
    assert_debug_snapshot!(run("'hello' = 'hello'"));
}

#[test]
fn test_compare_general_eq_sequence_true() {
    assert_debug_snapshot!(run("(1, 2) = (3, 2)"));
}

#[test]
fn test_compare_general_eq_sequence_false() {
    assert_debug_snapshot!(run("(1, 2) = (3, 4)"));
}

#[test]
fn test_generate_id() {
    assert_debug_snapshot!(run_xml(r#"<doc><a/><b/><c/></doc>"#, "generate-id(doc/a)",));
}

#[test]
fn test_fn_string() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><p>Hello world!</p></doc>"#,
        "/doc/p/string()",
    ));
}

#[test]
fn test_let_uses_own_variable() {
    assert_debug_snapshot!(run("let $x := $x return $x"));
}

#[test]
fn test_static_function_call_nested() {
    assert_debug_snapshot!(run(r#"fn:string-join(("A"),xs:string("A"))"#));
}

#[test]
fn test_run_unary_minus() {
    assert_debug_snapshot!(run("-1"));
}

#[test]
fn test_cast_integer_as_string() {
    assert_debug_snapshot!(run("1 cast as xs:string"));
}

#[test]
fn test_cast_empty_sequence_as_string() {
    assert_debug_snapshot!(run("() cast as xs:string"));
}

#[test]
fn test_cast_empty_sequence_as_string_question_mark() {
    assert_debug_snapshot!(run("() cast as xs:string?"));
}

#[test]
fn test_case_as_any_uri() {
    assert_debug_snapshot!(run("'http://example.com' cast as xs:anyURI"));
}

#[test]
fn test_cast_as_normalized_string() {
    assert_debug_snapshot!(run("'foo\nbar' cast as xs:normalizedString"));
}

#[test]
fn test_cast_as_token() {
    assert_debug_snapshot!(run("'  foo\n\nbar ' cast as xs:token"));
}

#[test]
fn test_cast_as_language() {
    assert_debug_snapshot!(run("'en' cast as xs:language"));
}

#[test]
fn test_cast_as_language_fails() {
    assert_debug_snapshot!(run("'en us' cast as xs:language"));
}

#[test]
fn test_cast_as_nmtoken() {
    assert_debug_snapshot!(run("'foobar' cast as xs:NMTOKEN"));
}

#[test]
fn test_cast_as_nmtoken_fails() {
    assert_debug_snapshot!(run("'foo bar' cast as xs:NMTOKEN"));
}

#[test]
fn test_cast_as_name() {
    assert_debug_snapshot!(run("'foobar' cast as xs:Name"));
}

#[test]
fn test_cast_as_name_with_colon() {
    assert_debug_snapshot!(run("'foo:bar' cast as xs:Name"));
}

#[test]
fn test_cast_as_name_fails() {
    assert_debug_snapshot!(run("'foo bar' cast as xs:Name"));
}

#[test]
fn test_cast_as_ncname() {
    assert_debug_snapshot!(run("'foobar' cast as xs:NCName"));
}

#[test]
fn test_cast_as_ncname_with_colon_fails() {
    assert_debug_snapshot!(run("'foo:bar' cast as xs:NCName"));
}

#[test]
fn test_cast_as_qname() {
    assert_debug_snapshot!(run("'xs:bar' cast as xs:QName"));
}

#[test]
fn test_cast_as_qname_fails_unknown_prefix() {
    assert_debug_snapshot!(run("'foo:bar' cast as xs:QName"));
}

#[test]
fn test_cast_as_qname_fails_multiple_prefixes() {
    assert_debug_snapshot!(run("'xs:bar:baz' cast as xs:QName"));
}

#[test]
fn test_cast_as_qname_fails_illegal_value() {
    assert_debug_snapshot!(run("'bar baz' cast as xs:QName"));
}

#[test]
fn test_xs_qname() {
    assert_debug_snapshot!(run("xs:QName('xs:bar')"));
}

#[test]
fn test_cast_as_hex_binary() {
    assert_debug_snapshot!(run("'ff' cast as xs:hexBinary"));
}

#[test]
fn test_case_as_hex_binary_fails() {
    assert_debug_snapshot!(run("'f' cast as xs:hexBinary"));
}

#[test]
fn test_cast_as_base64_binary() {
    // "hello" encoded
    assert_debug_snapshot!(run("'aGVsbG8=' cast as xs:base64Binary"));
}

#[test]
fn test_cast_as_base64_binary_fails() {
    assert_debug_snapshot!(run("'flurb' cast as xs:base64Binary"));
}

#[test]
fn test_cast_as_year_month_duration() {
    assert_debug_snapshot!(run("'P1Y2M' cast as xs:yearMonthDuration"));
}

#[test]
fn test_cast_as_year_month_duration_back_to_string() {
    assert_debug_snapshot!(run(
        "('P14M' cast as xs:yearMonthDuration) cast as xs:string"
    ));
}

#[test]
fn test_cast_as_day_time_duration_back_to_string() {
    assert_debug_snapshot!(run(
        "('P1DT2H3M4S' cast as xs:dayTimeDuration) cast as xs:string"
    ));
}

#[test]
fn test_cast_as_day_time_duration_back_to_string2() {
    // should come out at P1DT1h, as 90000 seconds is 25 hours
    assert_debug_snapshot!(run(
        "('PT90000S' cast as xs:dayTimeDuration) cast as xs:string"
    ));
}

#[test]
fn test_cast_duration_back_to_string() {
    assert_debug_snapshot!(run(
        "('P1Y2M3DT4H5M6S' cast as xs:duration) cast as xs:string"
    ));
}

#[test]
fn test_cast_duration_back_to_string2() {
    assert_debug_snapshot!(run("('P20M' cast as xs:duration) cast as xs:string"));
}

#[test]
fn test_cast_date_time() {
    assert_debug_snapshot!(run("'2019-01-01T00:00:00' cast as xs:dateTime"));
}

#[test]
fn test_cast_date_time_z() {
    assert_debug_snapshot!(run("'2019-01-01T00:00:00Z' cast as xs:dateTime"));
}

#[test]
fn test_cast_date_time_offset() {
    assert_debug_snapshot!(run("'2019-01-01T00:00:00+01:00' cast as xs:dateTime"));
}

#[test]
fn test_cast_date_time_back_to_string_naive() {
    assert_debug_snapshot!(run(
        "('2019-01-03T15:14:30' cast as xs:dateTime) cast as xs:string"
    ));
}

#[test]
fn test_cast_date_time_back_to_string_z() {
    assert_debug_snapshot!(run(
        "('2019-01-03T15:14:30Z' cast as xs:dateTime) cast as xs:string"
    ));
}

#[test]
fn test_cast_date_time_back_to_string_offset() {
    assert_debug_snapshot!(run(
        "('2019-01-03T15:14:30+01:00' cast as xs:dateTime) cast as xs:string"
    ));
}

#[test]
fn test_cast_date_time_millis_back_to_string() {
    assert_debug_snapshot!(run(
        "('2019-01-03T15:14:30.125' cast as xs:dateTime) cast as xs:string"
    ));
}

#[test]
fn test_cast_date_time_stamp() {
    assert_debug_snapshot!(run(
        "'2019-01-01T00:00:00.123+01:00' cast as xs:dateTimeStamp"
    ));
}

#[test]
fn test_cast_date_time_stamp_no_millis_back_to_string() {
    assert_debug_snapshot!(run(
        "('2019-01-03T15:14:30+01:00' cast as xs:dateTimeStamp) cast as xs:string"
    ));
}

#[test]
fn test_cast_date_time_stamp_millis_back_to_string() {
    assert_debug_snapshot!(run(
        "('2019-01-03T15:14:30.123+01:00' cast as xs:dateTimeStamp) cast as xs:string"
    ));
}

#[test]
fn test_cast_time() {
    assert_debug_snapshot!(run("'00:00:00' cast as xs:time"));
}

#[test]
fn test_cast_time_z() {
    assert_debug_snapshot!(run("'00:00:00Z' cast as xs:time"));
}

#[test]
fn test_cast_time_naive_back_to_string() {
    assert_debug_snapshot!(run("('15:14:30' cast as xs:time) cast as xs:string"));
}

#[test]
fn test_cast_time_millis_back_to_string() {
    assert_debug_snapshot!(run("('15:14:30.123' cast as xs:time) cast as xs:string"));
}

#[test]
fn test_cast_time_z_back_to_string() {
    assert_debug_snapshot!(run("('15:14:30Z' cast as xs:time) cast as xs:string"));
}

#[test]
fn test_cast_date() {
    assert_debug_snapshot!(run("'2019-01-01' cast as xs:date"));
}

#[test]
fn test_cast_date_naive_back_to_string() {
    assert_debug_snapshot!(run("('2019-01-03' cast as xs:date) cast as xs:string"));
}

#[test]
fn test_cast_date_z_back_to_string() {
    assert_debug_snapshot!(run("('2019-01-03Z' cast as xs:date) cast as xs:string"));
}

#[test]
fn test_cast_date_z() {
    assert_debug_snapshot!(run("'2019-01-01Z' cast as xs:date"));
}

#[test]
fn test_cast_g_year_month() {
    assert_debug_snapshot!(run("'2019-01' cast as xs:gYearMonth"));
}

#[test]
fn test_cast_g_year_month_back_to_string() {
    assert_debug_snapshot!(run("('2019-01' cast as xs:gYearMonth) cast as xs:string"));
}

#[test]
fn test_cast_g_year_month_tz() {
    assert_debug_snapshot!(run("'2019-01Z' cast as xs:gYearMonth"));
}

#[test]
fn test_cast_g_year() {
    assert_debug_snapshot!(run("'2019' cast as xs:gYear"));
}

#[test]
fn test_cast_g_year_back_to_string() {
    assert_debug_snapshot!(run("('2019' cast as xs:gYear) cast as xs:string"));
}

#[test]
fn test_cast_g_year_tz() {
    assert_debug_snapshot!(run("'2019Z' cast as xs:gYear"));
}

#[test]
fn test_cast_g_year_longer() {
    assert_debug_snapshot!(run("'20190' cast as xs:gYear"));
}

#[test]
fn test_cast_g_year_longer_back_to_string() {
    assert_debug_snapshot!(run("('20190' cast as xs:gYear) cast as xs:string"));
}

#[test]
fn test_cast_g_month_day() {
    assert_debug_snapshot!(run("'--01-01' cast as xs:gMonthDay"));
}

#[test]
fn test_cast_g_month_day_back_to_string() {
    assert_debug_snapshot!(run("('--06-21' cast as xs:gMonthDay) cast as xs:string"));
}

#[test]
fn test_cast_g_month_day_tz() {
    assert_debug_snapshot!(run("'--01-01Z' cast as xs:gMonthDay"));
}

#[test]
fn test_cast_g_day() {
    assert_debug_snapshot!(run("'---01' cast as xs:gDay"));
}

#[test]
fn test_cast_g_day_back_to_string() {
    assert_debug_snapshot!(run("('---01' cast as xs:gDay) cast as xs:string"));
}

#[test]
fn test_cast_g_day_tz() {
    assert_debug_snapshot!(run("'---01Z' cast as xs:gDay"));
}

#[test]
fn test_cast_g_month() {
    assert_debug_snapshot!(run("'--01' cast as xs:gMonth"));
}

#[test]
fn test_cast_g_month_back_to_string() {
    assert_debug_snapshot!(run("('--01' cast as xs:gMonth) cast as xs:string"));
}

#[test]
fn test_cast_g_month_tz() {
    assert_debug_snapshot!(run("'--01Z' cast as xs:gMonth"));
}

#[test]
fn test_castable_as_integer_success() {
    assert_debug_snapshot!(run("1 castable as xs:integer"));
}

#[test]
fn test_castable_as_integer_failure() {
    assert_debug_snapshot!(run("'A' castable as xs:integer"));
}

#[test]
fn test_castable_as_integer_empty_sequence_fails() {
    assert_debug_snapshot!(run("() castable as xs:integer"));
}

#[test]
fn test_castable_as_integer_empty_sequence_question_mark() {
    assert_debug_snapshot!(run("() castable as xs:integer?"));
}

#[test]
fn test_instance_of_one() {
    assert_debug_snapshot!(run("1 instance of xs:integer"));
}

#[test]
fn test_instance_of_one_fails() {
    assert_debug_snapshot!(run("() instance of xs:integer"));
}

#[test]
fn test_instance_of_many() {
    assert_debug_snapshot!(run("(1, 2) instance of xs:integer*"));
}

#[test]
fn test_instance_of_node() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/></doc>"#,
        "doc/a instance of element(a)",
    ));
}

#[test]
fn test_instance_of_node_fails() {
    assert_debug_snapshot!(run_xml(
        r#"<doc><a/></doc>"#,
        "doc/a instance of element(b)",
    ));
}

#[test]
fn test_kind_test_in_path() -> error::Result<()> {
    assert_nodes(r#"<doc><a/>foo<b/></doc>"#, "doc/element()", |xot, root| {
        let doc_el = xot.document_element(root).unwrap();
        let a = xot.first_child(doc_el).unwrap();
        let text = xot.next_sibling(a).unwrap();
        let b = xot.next_sibling(text).unwrap();
        vec![a, b]
    })
}

#[test]
fn test_negative_result_when_adding_day_time_durations() {
    assert_debug_snapshot!(run(
        "(xs:date('0001-01-01Z') + xs:dayTimeDuration('-P11DT02H02M')) cast as xs:string"
    ));
}

#[test]
fn test_negative_result_when_subtracting_day_time_durations() {
    assert_debug_snapshot!(run(
        "(xs:date('0001-01-01Z') - xs:dayTimeDuration('P11DT02H02M')) cast as xs:string"
    ));
}

#[test]
fn test_compare_same() {
    assert_debug_snapshot!(run("compare('str', 'str') instance of xs:integer"));
}

#[test]
fn test_compare_complex_collation_argument() {
    assert_debug_snapshot!(run(
        "compare('a', 'b', ((), 'http://www.w3.org/2005/xpath-functions/collation/codepoint', ()))"
    ));
}

#[test]
fn test_xs_double_nan() {
    assert_debug_snapshot!(run("xs:double('NaN')"));
}

#[test]
fn test_xs_double_nan_ne_to_itself() {
    assert_debug_snapshot!(run("xs:double('NaN') ne xs:double('NaN')"));
}

#[test]
fn test_round_1_1() {
    assert_debug_snapshot!(run("round(1.1)"));
}

#[test]
fn test_negative_round_integer() {
    assert_debug_snapshot!(run("round(123, -2)"));
}

#[test]
fn test_negative_round_integer2() {
    assert_debug_snapshot!(run("round(151, -2)"));
}

#[test]
fn test_negative_round_integer3() {
    assert_debug_snapshot!(run("round(-123, -2)"));
}

#[test]
fn test_negative_round_integer4() {
    assert_debug_snapshot!(run("round(-151, -2)"));
}

#[test]
fn test_deep_equal_equal_to_itself() {
    assert_debug_snapshot!(run_xml(r#"<doc><a/></doc>"#, "deep-equal(/, /)",));
}

#[test]
fn test_function_parameters() {
    assert_debug_snapshot!(run(
        "let $apply := function($x as xs:integer, $f as function(xs:integer) as xs:integer) as xs:integer {
            $f($x)
         } return $apply(3, function($x) { $x + 1 })"
    ))
}

#[test]
fn test_qname_without_prefix() {
    assert_debug_snapshot!(run("QName('http://example.com', 'foo')"));
}

#[test]
fn test_run_focus_independent_function_on_focus() {
    assert_debug_snapshot!(run_xml(r#"<doc><a/></doc>"#, "doc/a/default-collation()"));
}

#[test]
fn test_run_function_lookup_on_focus() {
    assert_debug_snapshot!(run_xml(
        r#"<root/>"#,
        "/root/function-lookup(fn:QName('http://www.w3.org/2005/xpath-functions', 'node-name'), 0)()"
    ));
}

#[test]
fn test_curly_array() {
    assert_debug_snapshot!(run("array {'a', 2, 3}(1)"));
}

#[test]
fn test_square_array() {
    assert_debug_snapshot!(run("['a', 2, 3](1)"));
}

#[test]
fn test_square_array_sequence() {
    assert_debug_snapshot!(run("[('a', 'b'), 2, 3](1)"));
}

#[test]
fn test_curly_map() {
    assert_debug_snapshot!(run("map {'a' : 'b'}('a')"));
}

#[test]
fn test_cast_negative_zero() {
    assert_debug_snapshot!(run("xs:unsignedLong('-0')"));
}

// XML elements whose local names match XPath axis names or keywords must be
// addressable via qualified names like `ex:child`, `ex:parent`, etc.
//
// Example XML that uses axis names as element names:
//
//   <data xmlns:ex="http://example.com/ex">
//     <ex:child>...</ex:child>
//     <ex:parent>...</ex:parent>
//     <ex:self>...</ex:self>
//   </data>

#[test]
fn test_keyword_element_name_unprefixed() {
    // "child" as a plain element name (no namespace prefix) — the parser
    // handles this via parser_keyword() which already includes all keywords
    assert_debug_snapshot!(run_xml(
        "<data><child>found it</child></data>",
        "//child/string()",
    ));
}

#[test]
fn test_keyword_qname_child() {
    assert_debug_snapshot!(run_xml_with_ns(
        r#"<data xmlns:ex="http://example.com/ex"><ex:child>found it</ex:child></data>"#,
        "//ex:child/string()",
        &[("ex", "http://example.com/ex")]
    ));
}

#[test]
fn test_keyword_qname_parent() {
    assert_debug_snapshot!(run_xml_with_ns(
        r#"<data xmlns:ex="http://example.com/ex"><ex:parent>found it</ex:parent></data>"#,
        "//ex:parent/string()",
        &[("ex", "http://example.com/ex")]
    ));
}

#[test]
fn test_keyword_qname_self() {
    assert_debug_snapshot!(run_xml_with_ns(
        r#"<data xmlns:ex="http://example.com/ex"><ex:self>found it</ex:self></data>"#,
        "//ex:self/string()",
        &[("ex", "http://example.com/ex")]
    ));
}

#[test]
fn test_keyword_qname_descendant() {
    assert_debug_snapshot!(run_xml_with_ns(
        r#"<data xmlns:ex="http://example.com/ex"><ex:descendant>found it</ex:descendant></data>"#,
        "//ex:descendant/string()",
        &[("ex", "http://example.com/ex")]
    ));
}

#[test]
fn test_keyword_qname_ancestor() {
    assert_debug_snapshot!(run_xml_with_ns(
        r#"<data xmlns:ex="http://example.com/ex"><ex:ancestor>found it</ex:ancestor></data>"#,
        "//ex:ancestor/string()",
        &[("ex", "http://example.com/ex")]
    ));
}

#[test]
fn test_keyword_qname_or() {
    assert_debug_snapshot!(run_xml_with_ns(
        r#"<data xmlns:ex="http://example.com/ex"><ex:or>found it</ex:or></data>"#,
        "//ex:or/string()",
        &[("ex", "http://example.com/ex")]
    ));
}

#[test]
fn test_keyword_qname_and() {
    assert_debug_snapshot!(run_xml_with_ns(
        r#"<data xmlns:ex="http://example.com/ex"><ex:and>found it</ex:and></data>"#,
        "//ex:and/string()",
        &[("ex", "http://example.com/ex")]
    ));
}

// `Q{}local` is read as a name written without a prefix, and so takes the
// default element namespace, where XPath 3.1 section 2 has its namespace
// absent: a known departure. A keyword after `Q{}` is therefore not
// joined into a name, as upstream joined none after any braced literal:
// the expression stays a syntax error, and selects nothing in the default
// namespace. `Q{uri}keyword` is a name.
#[test]
fn test_braced_name_without_namespace_and_a_keyword_is_a_syntax_error() {
    const XML: &str =
        r#"<r xmlns="http://example.com/u"><div/><if/><plain/><mod/><ancestor/><INF/></r>"#;
    const U: &str = "http://example.com/u";
    for xpath in [
        "/*/Q{}div",
        // an operator, an axis name, and a name the lexer reads as a token
        // in every dialect though it is a keyword in one only
        "/*/Q{}mod",
        "/*/Q{}ancestor",
        "/*/Q{}INF",
        "/*/element(Q{}div)",
        "/*/*/self::Q{}if",
        "/*/child::Q{}if",
        "/*/@Q{}div",
        "let $Q{}if := 1 return $Q{}if",
        "$Q{}div",
        "Q{}if(1)",
        "Q{}div#1",
        "1 => Q{}div()",
    ] {
        let error = run_xml_default_ns(XML, xpath, U).expect_err(xpath);
        assert_eq!(error.error, error::ErrorValue::XPST0003, "for `{xpath}`");
    }
    for xpath in [
        "/*/Q{http://example.com/u}div",
        "/*/element(Q{http://example.com/u}div)",
        "/*/*/self::Q{http://example.com/u}if",
        "/*/Q{http://example.com/u}mod",
        "/*/Q{http://example.com/u}ancestor",
        "/*/Q{http://example.com/u}INF",
        "/*/INF",
        // no keyword: read without a prefix, as before
        "/*/Q{}plain",
    ] {
        let selected = run_xml_default_ns(XML, xpath, U).expect(xpath);
        assert_eq!(selected.iter().count(), 1, "for `{xpath}`");
    }
}

// XPath 3.1 section 2: "The namespace URI value in a URIQualifiedName is
// whitespace normalized according to the rules for the xs:anyURI type."
// Whitespace at either end goes, and a run of it within is one space.
#[test]
fn test_braced_uri_literal_is_whitespace_normalized() {
    const XML: &str = r#"<r xmlns="http://example.com/u"><a/><div/><x xmlns="a b"/></r>"#;
    const U: &str = "http://example.com/u";
    for (xpath, count) in [
        ("/*/Q{ http://example.com/u }a", 1),
        ("/*/Q{\thttp://example.com/u\r\n}a", 1),
        ("/*/element(Q{ http://example.com/u }a)", 1),
        // a keyword as the local name
        ("/*/Q{ http://example.com/u }div", 1),
        ("/*/Q{ http://example.com/u }*", 2),
        ("/*/Q{a b}x", 1),
        ("/*/Q{a  b}x", 1),
        ("/*/Q{ a \t\n b }x", 1),
        ("/*/Q{a  b}*", 1),
        // Whitespace is that of XML: a no-break space is a character of
        // the URI as any other.
        ("/*/Q{\u{a0}http://example.com/u}a", 0),
        // Whitespace alone is no namespace, as `Q{}` is, and such a name
        // is read as one written without a prefix.
        ("/*/Q{ }a", 1),
    ] {
        let selected = run_xml_default_ns(XML, xpath, U).expect(xpath);
        assert_eq!(selected.iter().count(), count, "for `{xpath}`");
    }
    // so it takes no keyword as its local name
    for xpath in [
        "/*/Q{ }div",
        "/*/Q{\t\n}div",
        "/*/*/self::Q{  }div",
        "Q{ }if(1)",
    ] {
        let error = run_xml_default_ns(XML, xpath, U).expect_err(xpath);
        assert_eq!(error.error, error::ErrorValue::XPST0003, "for `{xpath}`");
    }
    // a function's name
    let counted = run_xml_default_ns(
        XML,
        "string(Q{ http://www.w3.org/2005/xpath-functions\n}count((1, 2)) + Q{\thttp://www.w3.org/2005/xpath-functions }count#1(3))",
        U,
    )
    .unwrap();
    let counted = counted.iter().next().unwrap();
    assert_eq!(counted.to_atomic().unwrap().to_string().unwrap(), "3");
}

// A string that is made a QName while an expression runs is a lexical
// xs:QName, `prefix:local` or `local` (F&O 3.1 sections 10.1, 10.2 and
// 19.1). It is not the text of an expression, where a name may be
// written `Q{uri}local` and a comment may stand: upstream read it with
// the parser of names in expressions, and so took both.
#[test]
fn test_a_qname_string_is_a_lexical_qname() {
    // What `xpath` gives for the string `s`, which is also the value of
    // the attribute `q`: `Q{uri}local/prefix` for a QName, the string of
    // another value, or the name of the error.
    fn outcome(s: &str, xpath: &str, default_namespaces: bool) -> String {
        let attribute = s.replace('\t', "&#9;").replace('\n', "&#10;");
        let result = if default_namespaces {
            let xml = format!(r#"<e xmlns="urn:e" xmlns:p="urn:p" q="{attribute}"/>"#);
            run_xml_default_ns(&xml, xpath, "urn:d")
        } else {
            let xml = format!(r#"<e xmlns:p="urn:p" q="{attribute}"/>"#);
            run_xml_with_ns(&xml, xpath, &[("p", "urn:p")])
        };
        match result {
            Ok(sequence) => {
                let item = sequence.iter().next().unwrap();
                item.to_atomic().unwrap().to_string().unwrap()
            }
            Err(error) => error.error.to_string(),
        }
    }
    fn qname(expression: &str) -> String {
        format!(
            "let $q := {expression} return concat('Q{{', namespace-uri-from-QName($q), '}}', \
             local-name-from-QName($q), '/', prefix-from-QName($q))"
        )
    }
    let casts = |s: &str| {
        [
            qname(&format!("xs:QName('{s}')")),
            qname(&format!("('{s}' cast as xs:QName)")),
            qname(&format!("(xs:untypedAtomic('{s}') cast as xs:QName)")),
        ]
    };

    // No lexical QName: a braced name, with a keyword or another local
    // name, with and without whitespace in the braces; a comment; and
    // what was refused before.
    for s in [
        "Q{u}a",
        "Q{u}if",
        "Q{}a",
        "Q{}if",
        "Q{ }ordinary",
        "Q{ }if",
        "Q{ u }a",
        "Q{ u }if",
        "Q{urn:p}a",
        "Q{u}p:a",
        "(:c:)a",
        "a(:c:)",
        "p:(:c:)a",
        "p :a",
        "a b",
        "1a",
        "p:a:b",
        ":a",
        "a:",
        "",
        "*",
        "a\u{a0}",
    ] {
        let mut cases = casts(s).map(|xpath| (xpath, "FORG0001")).to_vec();
        cases.extend([
            (format!("string('{s}' castable as xs:QName)"), "false"),
            (qname(&format!("QName('outer', '{s}')")), "FOCA0002"),
            (qname(&format!("QName('', '{s}')")), "FOCA0002"),
            (qname(&format!("QName((), '{s}')")), "FOCA0002"),
            // the code upstream raises for a string that is no name
            (qname(&format!("resolve-QName('{s}', /*)")), "XPST0003"),
            // a general comparison casts the untyped value
            ("string(/*/@q = QName('', 'a'))".to_string(), "FORG0001"),
        ]);
        for (xpath, expected) in cases {
            for default_namespaces in [false, true] {
                assert_eq!(
                    outcome(s, &xpath, default_namespaces),
                    expected,
                    "for {s:?} in `{xpath}`, default namespaces: {default_namespaces}"
                );
            }
        }
    }

    // A lexical QName, as before: a keyword is a name like any other, and
    // the whitespace of XML at either end does not count. The columns are
    // a cast, `fn:QName` with a namespace, and `fn:resolve-QName`.
    const XML_NS: &str = "Q{http://www.w3.org/XML/1998/namespace}a/xml";
    for (s, cast, constructed, resolved) in [
        ("a", "Q{}a/", "Q{outer}a/", "Q{}a/"),
        ("p:a", "Q{urn:p}a/p", "Q{outer}a/p", "Q{urn:p}a/p"),
        ("if", "Q{}if/", "Q{outer}if/", "Q{}if/"),
        ("p:if", "Q{urn:p}if/p", "Q{outer}if/p", "Q{urn:p}if/p"),
        ("INF", "Q{}INF/", "Q{outer}INF/", "Q{}INF/"),
        ("p:mod", "Q{urn:p}mod/p", "Q{outer}mod/p", "Q{urn:p}mod/p"),
        ("a-b.c", "Q{}a-b.c/", "Q{outer}a-b.c/", "Q{}a-b.c/"),
        ("\u{e9}", "Q{}\u{e9}/", "Q{outer}\u{e9}/", "Q{}\u{e9}/"),
        (" a ", "Q{}a/", "Q{outer}a/", "Q{}a/"),
        // `fn:QName` takes the prefix from the string as it is given, so
        // whitespace before a prefix is refused there, as upstream
        ("\tp:a\n", "Q{urn:p}a/p", "FOCA0002", "Q{urn:p}a/p"),
        // a prefix that is not bound: the codes are upstream's
        ("x:a", "FORG0001", "Q{outer}a/x", "XPST0081"),
        ("xml:a", XML_NS, "Q{outer}a/xml", XML_NS),
    ] {
        for xpath in casts(s) {
            assert_eq!(outcome(s, &xpath, false), cast, "for {s:?} in `{xpath}`");
        }
        let xpath = format!("string('{s}' castable as xs:QName)");
        let castable = if cast == "FORG0001" { "false" } else { "true" };
        assert_eq!(outcome(s, &xpath, false), castable, "for {s:?}");
        let xpath = qname(&format!("QName('outer', '{s}')"));
        assert_eq!(outcome(s, &xpath, false), constructed, "for {s:?}");
        let xpath = qname(&format!("resolve-QName('{s}', /*)"));
        assert_eq!(outcome(s, &xpath, false), resolved, "for {s:?}");
    }
    // a name without a prefix takes the default element namespace: the
    // static one in a cast, the element's in `fn:resolve-QName`
    for (xpath, expected) in [
        (qname("xs:QName('a')"), "Q{urn:d}a/"),
        (qname("resolve-QName('a', /*)"), "Q{urn:e}a/"),
        (qname("resolve-QName(' p:if ', /*)"), "Q{urn:p}if/p"),
    ] {
        assert_eq!(outcome("a", &xpath, true), expected, "for `{xpath}`");
    }
    assert_eq!(
        outcome("p:a", "string(/*/@q = QName('urn:p', 'a'))", false),
        "true"
    );
    assert_eq!(
        outcome(" a\n", "string(/*/@q = QName('', 'a'))", false),
        "true"
    );
}

// XPath 3.1 section 2: "It is a static error [err:XQST0070] if the
// namespace URI for an EQName is http://www.w3.org/2000/xmlns/." The URI
// is the normalized one, and a name is in that namespace however it is
// written: with the URI in braces, or with a prefix a host bound to it.
// That a host can bind a prefix to it at all is a known departure from
// XPath 3.1 Appendix F, which makes a prefix other than `xmlns` bound to
// that URI XQST0070: the binding is taken, and a name written with it is
// refused.
#[test]
fn test_a_name_in_the_xmlns_namespace_is_an_error() {
    const XML: &str = r#"<r><a b="1"/></r>"#;
    const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
    let bound = [("p", XMLNS)];
    let braced = [
        format!("Q{{{XMLNS}}}"),
        format!("Q{{ {XMLNS}}}"),
        format!("Q{{\t{XMLNS}\n}}"),
    ];
    for spelled in braced.iter().cloned().chain(["p:".to_string()]) {
        for (before, name, after) in [
            ("/*/", "a", ""),
            ("/*/element(", "a", ")"),
            ("/*/attribute(", "b", ")"),
            ("/*/*/@", "b", ""),
            ("/*/child::", "a", ""),
            ("$", "v", ""),
            ("let $", "v", " := 17 return 2"),
            ("for $", "v", " in 17 return 2"),
            ("function($", "v", ") { 1 }"),
            ("", "f", "()"),
            ("", "if", "(1)"),
            ("", "f", "#0"),
            ("1 => ", "f", "()"),
            ("1 instance of ", "t", ""),
            ("1 treat as ", "t", ""),
            ("1 cast as ", "t", ""),
            ("1 castable as ", "t", ""),
            ("function($v as ", "t", ") { 1 }"),
        ] {
            let xpath = format!("{before}{spelled}{name}{after}");
            let error = run_xml_with_ns(XML, &xpath, &bound).expect_err(&xpath);
            assert_eq!(error.error, error::ErrorValue::XQST0070, "for `{xpath}`");
            // the position is the name
            let span = error.span.expect("a position");
            assert_eq!(
                &xpath[span.range()],
                format!("{spelled}{name}"),
                "for `{xpath}`"
            );
        }
    }
    // A wildcard with a braced URI is no EQName, and no prefix is bound:
    // it selects what is in that namespace, which is nothing.
    for spelled in &braced {
        let xpath = format!("/*/{spelled}*");
        assert_eq!(run_xml(XML, &xpath).unwrap().iter().count(), 0);
    }
    // KNOWN DEPARTURE, not the rule: the wildcard `p:*` under a prefix
    // bound to that namespace selects nothing where XPath 3.1 Appendix F
    // has XQST0070 for the binding. A wildcard is no name the parser
    // makes, so the check of names does not see it, and the binding of a
    // host is not refused where the static context is built. This holds
    // what happens until that is decided; it is not what should happen.
    assert_eq!(
        run_xml_with_ns(XML, "/*/p:*", &bound)
            .unwrap()
            .iter()
            .count(),
        0
    );
    // the variable is not bound, under either spelling of its use
    for xpath in [
        "let $p:x := 17 return $p:x".to_string(),
        format!("let $x := 17 return $Q{{{XMLNS}}}x"),
    ] {
        let error = run_xml_with_ns(XML, &xpath, &bound).expect_err(&xpath);
        assert_eq!(error.error, error::ErrorValue::XQST0070, "for `{xpath}`");
    }
    // another namespace of XML is not refused
    for xpath in ["/*/Q{http://www.w3.org/XML/1998/namespace}a", "/*/xml:a"] {
        assert_eq!(run_xml(XML, xpath).unwrap().iter().count(), 0);
    }
}

// An error inside a kind test, a map test, an array test or a function
// test of a sequence type is that error at its own place, as it is in a
// step: a name such as `element` before `(` is not then read as the name
// of an atomic type, which would be XPST0051 at `element`.
#[test]
fn test_an_error_inside_a_test_of_a_sequence_type_is_its_own() {
    const XML: &str = r#"<r><a b="1"/></r>"#;
    const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
    let name = format!("Q{{{XMLNS}}}n");
    for (before, after) in [
        // what the same text is in a step
        ("/*/self::element(", ")"),
        ("/*/attribute::attribute(", ")"),
        ("1 instance of element(", ")"),
        ("1 instance of attribute(", ")"),
        ("1 instance of schema-element(", ")"),
        ("1 instance of schema-attribute(", ")"),
        ("1 instance of document-node(element(", "))"),
        ("1 instance of element(a, ", ")"),
        ("1 instance of attribute(a, ", ")"),
        ("1 instance of array(element(", "))"),
        ("1 instance of map(", ", item())"),
        ("1 instance of map(xs:string, element(", "))"),
        ("1 instance of function(element(", ")) as item()"),
        ("1 instance of function() as element(", ")"),
        ("1 instance of (element(", "))"),
        ("1 instance of element(", ")+"),
        ("1 treat as element(", ")"),
        ("function($v as element(", ")) { 1 }"),
        ("function() as element(", ") { 1 }"),
    ] {
        let xpath = format!("{before}{name}{after}");
        let error = run_xml(XML, &xpath).expect_err(&xpath);
        assert_eq!(error.error, error::ErrorValue::XQST0070, "for `{xpath}`");
        let span = error.span.expect("a position");
        assert_eq!(&xpath[span.range()], name, "for `{xpath}`");
    }
    // A type that is not known is XPST0051 at its own name, inside a test
    // too; and a name no `(` follows is the name of a type.
    for (xpath, at) in [
        ("1 instance of element(a, xs:nope)", "xs:nope"),
        ("1 instance of attribute(a, xs:nope)", "xs:nope"),
        (
            "1 instance of document-node(element(a, xs:nope))",
            "xs:nope",
        ),
        ("1 instance of array(xs:nope)", "xs:nope"),
        ("1 instance of map(xs:nope, item())", "xs:nope"),
        ("1 instance of map(xs:string, xs:nope)", "xs:nope"),
        ("1 instance of function(xs:nope) as item()", "xs:nope"),
        ("1 instance of function() as xs:nope", "xs:nope"),
        ("1 instance of xs:nope", "xs:nope"),
        ("1 instance of nope", "nope"),
        ("1 instance of element", "element"),
        ("1 instance of attribute+", "attribute"),
        ("1 instance of array", "array"),
        ("1 instance of map", "map"),
        ("1 instance of item", "item"),
        ("1 instance of function", "function"),
        ("1 instance of empty-sequence", "empty-sequence"),
        ("1 instance of array(element)", "element"),
    ] {
        let error = run_xml(XML, xpath).expect_err(xpath);
        assert_eq!(error.error, error::ErrorValue::XPST0051, "for `{xpath}`");
        let span = error.span.expect("a position");
        assert_eq!(&xpath[span.range()], at, "for `{xpath}`");
    }
    // what is wrong in the syntax of a test is XPST0003, where it is
    for (xpath, at) in [
        ("1 instance of element(1)", "1"),
        ("1 instance of text(a)", "a"),
        ("1 instance of item(a)", "a"),
        ("1 instance of empty-sequence(a)", "a"),
        ("1 instance of node(1)", "1"),
        ("1 instance of comment(x)", "x"),
        ("1 instance of namespace-node(x)", "x"),
        ("1 instance of processing-instruction(1)", "1"),
        ("1 instance of document-node(a)", "a"),
        ("1 instance of schema-element(1)", "1"),
        ("1 instance of schema-attribute(1)", "1"),
        ("1 instance of attribute(1)", "1"),
        ("1 instance of function(1) as item()", "1"),
        ("1 instance of map(xs:string)", ")"),
        ("1 instance of array()", ")"),
    ] {
        let error = run_xml(XML, xpath).expect_err(xpath);
        assert_eq!(error.error, error::ErrorValue::XPST0003, "for `{xpath}`");
        let span = error.span.expect("a position");
        assert_eq!(&xpath[span.range()], at, "for `{xpath}`");
    }
    // and what was a type or a test still is
    for (xpath, expected) in [
        ("string(1 instance of xs:integer)", "true"),
        ("string(/*/a instance of element(a))", "true"),
        (
            "string(/*/a/@b instance of attribute(b, xs:untypedAtomic))",
            "true",
        ),
        ("string([/*/a] instance of array(element()))", "true"),
        (
            "string(map { 'k': 1 } instance of map(xs:string, item()))",
            "true",
        ),
        ("string(1 instance of empty-sequence())", "false"),
    ] {
        let result = run_xml(XML, xpath).expect(xpath);
        assert_eq!(
            result
                .iter()
                .map(|item| item.to_atomic().unwrap().to_string().unwrap())
                .collect::<String>(),
            expected,
            "for `{xpath}`"
        );
    }
}
