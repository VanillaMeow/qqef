use qmlfmt::{FormatError, Options, Semicolons, format_source};

fn format_with(input: &str, options: &Options) -> String {
    let once = format_source(input, options).expect("Input formats");
    let twice = format_source(&once, options).expect("Output formats again");
    assert_eq!(once, twice, "a second run changed the output");
    once
}

#[track_caller]
fn check(input: &str, expected: &str) {
    assert_eq!(format_with(input, &Options::default()), expected);
}

/// Checks one member of an object.
#[track_caller]
fn check_member(input: &str, expected: &str) {
    let expected: String = expected
        .lines()
        .map(|line| match line {
            "" => "\n".to_owned(),
            line => format!("    {line}\n"),
        })
        .collect();
    check(
        &format!("Item {{\n{input}\n}}"),
        &format!("Item {{\n{expected}}}\n"),
    );
}

/// Checks statements in a function body.
#[track_caller]
fn check_js(input: &str, expected: &str) {
    let expected: String = expected
        .lines()
        .map(|line| match line {
            "" => "\n".to_owned(),
            line => format!("    {line}\n"),
        })
        .collect();
    check_member(
        &format!("function f() {{\n{input}\n}}"),
        &format!("function f() {{\n{expected}}}"),
    );
}

// Objects

#[test]
fn members_are_grouped_in_source_order() {
    check(
        r#"import QtQuick
Item { Text { text: "x" }
  onWidthChanged: { foo() }
  Behavior on x { NumberAnimation { duration: 1 } }
  component Foo: Item { width: 1 }
  height: 2; width: 1
  function foo() {}
  signal bar(string a)
  required model
  enum Kind { A, B = 2 }
  property int z: 3
  property int a
  id: root
  Component.onCompleted: foo()
  anchors { left: parent.left; right: parent.right }
}"#,
        r#"import QtQuick

Item {
    id: root

    enum Kind {
        A,
        B = 2
    }

    required model
    property int z: 3
    property int a

    signal bar(string a)

    function foo() {}

    Behavior on x {
        NumberAnimation {
            duration: 1
        }
    }
    height: 2
    width: 1
    anchors {
        left: parent.left
        right: parent.right
    }

    onWidthChanged: {
        foo()
    }
    Component.onCompleted: foo()

    Text {
        text: "x"
    }

    component Foo: Item {
        width: 1
    }
}
"#,
    );
}

#[test]
fn comments_move_with_their_member() {
    check(
        "// license\n\nimport QtQuick // qt\nItem {\n    // the label\n    Text {} // child\n\n    /* size\n     * in pixels */\n    width: 1 // wide\n    // last\n}\n// end\n",
        "// license\n\nimport QtQuick // qt\n\nItem {\n    /* size\n     * in pixels */\n    width: 1 // wide\n\n    // the label\n    Text {} // child\n    // last\n}\n// end\n",
    );
}

#[test]
fn grouping_can_be_turned_off() {
    let options = Options {
        group_members: false,
        ..Options::default()
    };
    assert_eq!(
        format_with(
            "Item { Text {} width: 1\n\n\n\nheight: 2; id: a }",
            &options
        ),
        "Item {\n    Text {}\n\n    width: 1\n\n    height: 2\n    id: a\n}\n"
    );
}

#[test]
fn blank_lines_collapse_to_one() {
    check_member("\n\nx: 1\n\n\n\ny: 2\nz: 3\n\n", "x: 1\n\ny: 2\nz: 3");
}

#[test]
fn header_and_annotations() {
    check(
        "pragma Singleton\npragma ComponentBehavior:Bound\nimport QtQuick 2.15 as Q;\nimport \"a\"\n@Deprecated { reason: \"no\" }\nItem {}",
        "pragma Singleton\npragma ComponentBehavior: Bound\n\nimport QtQuick 2.15 as Q\nimport \"a\"\n\n@Deprecated {\n    reason: \"no\"\n}\nItem {}\n",
    );
}

#[test]
fn object_arrays() {
    check_member(
        "states: [State { name: \"a\" }, State {}]",
        "states: [\n    State {\n        name: \"a\"\n    },\n    State {}\n]",
    );
}

#[test]
fn fmt_off_regions_are_untouched() {
    check(
        "Item {\n  Text {}\n  a:1\n  // fmt: off\n  matrix: [1,0,\n           0,1]\n  b:2 // two\n  // fmt: on\n  c:3\n}",
        "Item {\n    Text {}\n\n    a: 1\n  // fmt: off\n  matrix: [1,0,\n           0,1]\n  b:2 // two\n    // fmt: on\n    c: 3\n}\n",
    );
    check(
        "Item {\n  onA: {\n    a( 1 );\n    // fmt: off\n    b( 2 );\n  }\n}",
        "Item {\n    onA: {\n        a(1)\n    // fmt: off\n    b( 2 );\n    }\n}\n",
    );
}

// Wrapping

#[test]
fn operators_lead_their_lines() {
    check_member(
        "readonly property bool showsKeyboardOutline: enabled && activeFocus && (focusReason === Qt.TabFocusReason || focusReason === Qt.BacktabFocusReason || focusReason === Qt.ShortcutFocusReason)",
        "readonly property bool showsKeyboardOutline:
    enabled
    && activeFocus
    && (
        focusReason === Qt.TabFocusReason
        || focusReason === Qt.BacktabFocusReason
        || focusReason === Qt.ShortcutFocusReason
    )",
    );
}

#[test]
fn ternaries() {
    check_member(
        "palette.window: urgent ? Style.urgent : active ? Style.activeSurface : Style.neutralContainer",
        "palette.window:
    urgent ? Style.urgent
    : active ? Style.activeSurface
    : Style.neutralContainer",
    );
    check_member(
        "text: InventoryController.baskets.selected_basket_tag_count > 1 ? qsTr(\"Unpin %1 items\").arg(InventoryController.baskets.selected_basket_tag_count) : qsTr(\"Unpin item\")",
        "text:
    InventoryController.baskets.selected_basket_tag_count > 1
        ? qsTr(\"Unpin %1 items\")
            .arg(InventoryController.baskets.selected_basket_tag_count)
        : qsTr(\"Unpin item\")",
    );
}

#[test]
fn values_that_fit_on_the_next_line_move_there() {
    check_member(
        "color: chip.enabled && (chip.hovered || chip.visualFocus) ? Style.urgent : Style.text",
        "color:
    chip.enabled && (chip.hovered || chip.visualFocus) ? Style.urgent : Style.text",
    );
}

#[test]
fn call_chains() {
    check_member(
        "Accessible.name: qsTr(\"%1 by %2, %3 ratings\").arg(catalogDelegate.name).arg(catalogDelegate.author || qsTr(\"guest author\")).arg(catalogDelegate.ratedCount)",
        "Accessible.name:
    qsTr(\"%1 by %2, %3 ratings\")
        .arg(catalogDelegate.name)
        .arg(catalogDelegate.author || qsTr(\"guest author\"))
        .arg(catalogDelegate.ratedCount)",
    );
}

#[test]
fn arguments() {
    check_member(
        "implicitHeight: Math.max(banner.height, titleText.implicitHeight, extraText.implicitHeight, spinner.visible ? spinner.height : 0)",
        "implicitHeight: Math.max(
    banner.height,
    titleText.implicitHeight,
    extraText.implicitHeight,
    spinner.visible ? spinner.height : 0
)",
    );
}

#[test]
fn strings_are_never_split() {
    let long = "x".repeat(100);
    check_member(
        &format!("text: qsTr(\"{long}\")"),
        &format!("text: qsTr(\"{long}\")"),
    );
}

#[test]
fn long_conditions() {
    check_js(
        "if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) { a() } else b();",
        "if (
    event.key === Qt.Key_Return
    || event.key === Qt.Key_Enter
    || event.key === Qt.Key_Space
) {
    a()
} else
    b()",
    );
}

#[test]
fn return_keeps_its_value_on_the_line() {
    check_js(
        "return InventoryController.baskets.selected_tag_id !== \"\" && !InventoryController.baskets.busy;",
        "return InventoryController.baskets.selected_tag_id !== \"\"
    && !InventoryController.baskets.busy",
    );
}

#[test]
fn callbacks_stay_on_the_opening_line() {
    check_js(
        "Qt.callLater(() => { a() }); foo.then(x => { b(x) }); request(url, function(r) { c(r); });",
        "Qt.callLater(() => {
    a()
})
foo.then(x => {
    b(x)
})
request(url, function (r) {
    c(r)
})",
    );
}

#[test]
fn objects_and_arrays_keep_their_shape() {
    check_member(
        "a: ({x: 1, y: 2})\nb: [1,2]\nc: [\n1,2]\nd: [1,2,]\ne: ({\nx: 1})",
        "a: ({ x: 1, y: 2 })
b: [1, 2]
c: [
    1,
    2
]
d: [
    1,
    2,
]
e: ({
    x: 1
})",
    );
}

// Statements

#[test]
fn statements() {
    check_js(
        "for(let i=0,j=1;i<3;i++)x();for(;;){} for(const k in o){a()} do{a()}while(b);while(1)break;
try{a()}catch(e){b()}finally{c()}
switch(a){case 1:case 2:{b()} default:c();break}
let p=1,q;throw new Foo(1);",
        "for (let i = 0, j = 1; i < 3; i++)
    x()
for (;;) {}
for (const k in o) {
    a()
}
do {
    a()
} while (b)
while (1)
    break
try {
    a()
} catch (e) {
    b()
} finally {
    c()
}
switch (a) {
case 1:
case 2: {
    b()
}
default:
    c()
    break
}
let p = 1, q
throw new Foo(1)",
    );
}

#[test]
fn expressions() {
    check_js(
        "a=b?.c?.[0]??-1;x=- -y;typeof z;delete a.b;i++;f(...g);h=async(a,b=2)=>{await a};k=v=>v*2;m=n as Foo;s=`a ${ b }`;r=/a b/g",
        "a = b?.c?.[0] ?? -1
x = - -y
typeof z
delete a.b
i++
f(...g)
h = async (a, b = 2) => {
    await a
}
k = v => v * 2
m = n as Foo
s = `a ${ b }`
r = /a b/g",
    );
}

#[test]
fn essential_semicolons_stay() {
    check_js(
        "a();\n(b)();\nc();\n[1].d();\ne();\n++f;",
        "a();\n(b)()\nc();\n[1].d()\ne()\n++f",
    );
    check_member("onA: { b: false; }", "onA: {\n    b: false;\n}");
}

#[test]
fn semicolons_can_be_kept_everywhere() {
    let options = Options {
        semicolons: Semicolons::Always,
        ..Options::default()
    };
    assert_eq!(
        format_with(
            "Item { width: 1; onA: { let a = 1\n if (a) { return }\n b() } }",
            &options
        ),
        "Item {\n    width: 1\n\n    onA: {\n        let a = 1;\n        if (a) {\n            return;\n        }\n        b();\n    }\n}\n"
    );
}

// Comments in odd places

#[test]
fn comments_between_operands() {
    check_member(
        "a: b.length === 0 && // one\n   c && // two\n   // three\n   d // four",
        "a:
    b.length === 0 // one
    && c // two
    &&
    // three
    d // four",
    );
}

#[test]
fn comments_in_calls_and_chains() {
    check_js(
        "a = b.c(1) // one\n .d(2) // two\n .e(3) // three\nf(a, // first\n b /* second */,\n // last\n);\ng(/* none */);",
        "a =
    b.c(1) // one
        .d(2) // two
        .e(3) // three
f(
    a, // first
    b /* second */,
    // last
)
g(/* none */)",
    );
}

#[test]
fn comments_above_do_not_break_what_follows() {
    check_js(
        "// why\na(1).b(2).c(3);\n// why\nd && e(\n // why\n f || g, h)",
        "// why
a(1).b(2).c(3)
// why
d
    && e(
        // why
        f || g,
        h
    )",
    );
    check_member(
        "x: // one\n // two\n a && b\ny:\n // three\n a ? b : c",
        "x: // one
    // two
    a && b
y:
    // three
    a ? b : c",
    );
}

#[test]
fn comments_in_ternaries() {
    check_member(
        "a: b /* one */ ? c : d\ne: b ? // two\n c : // three\n d\nf: b\n /* four */ ? c : d\ng: /* five */ a.b ? c : d ? e : f\nh: /* six */ a ? c : d ? e : f",
        "a: b /* one */ ? c : d
e:
    b // two
        ? c // three
        : d
f: b /* four */ ? c : d
g: /* five */ a.b ? c : d ? e : f
h: /* six */ a ? c : d ? e : f",
    );
}

#[test]
fn block_comments_of_several_lines() {
    check_js(
        "a();\n  /* one\n     two\n   three */\n  c()",
        "a()
/* one
   two
 three */
c()",
    );
}

#[test]
fn block_comments_beside_code_are_untouched() {
    check(
        "import /* a\n b */ QtQuick\nItem { x: f(/* one\n two */ 1) }",
        "import /* a\n b */ QtQuick\n\nItem {\n    x: f(/* one\n two */ 1)\n}\n",
    );
    check(
        "Item {\n  x: 1 /* one\n two */\n  y: 2\n}",
        "Item {\n    x: 1 /* one\n two */\n    y: 2\n}\n",
    );
}

#[test]
fn block_comments_before_a_closing_brace() {
    check_member(
        "Item { x: 1\n /* one\n two */ }",
        "Item {
    x: 1
    /* one
    two */
}",
    );
}

#[test]
fn comments_around_else() {
    check_js(
        "if (a) { // yes\n b() } // done\n// otherwise\nelse { // no\n // nothing\n }",
        "if (a) { // yes
    b()
} // done
// otherwise
else { // no
    // nothing
}",
    );
}

// Files

#[test]
fn line_endings_and_bom_survive() {
    check(
        "\u{feff}Item {\r\n  x:1\r\n}\r\n",
        "\u{feff}Item {\r\n    x: 1\r\n}\r\n",
    );
}

#[test]
fn syntax_errors_are_reported() {
    let error =
        format_source("Item {\n  x: (\n}", &Options::default()).expect_err("A syntax error");
    assert!(matches!(error, FormatError::Syntax(_)));
}
