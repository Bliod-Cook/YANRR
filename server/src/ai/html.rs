//! HTML translated a run of text at a time, so that markup, media and code stay as they are.

use std::collections::HashSet;

use dom_query::{Document, NodeId, NodeRef};

use crate::html::{BLOCKS, HIDDEN, MEDIA, named};

/// Blocks of code, whose text is left as it is.
const CODE: &[&str] = &["pre"];

/// The text of each run in `html`, in order.
pub fn texts(html: &str) -> Vec<String> {
    let document = Document::fragment(html);
    runs(&document.html_root())
        .map(|(_, source)| normalize_whitespace(&source))
        .collect()
}

/// `html` with each run replaced by its translation, or followed by it when `bilingual`;
/// `translations` are those of [`texts`], in order.
pub fn translated(html: &str, translations: &[String], bilingual: bool) -> String {
    let document = Document::fragment(html);
    let root = document.html_root();
    for ((run, source), translation) in runs(&root).zip(translations) {
        let translation = document.tree.new_text(translation.as_str());
        if bilingual {
            let last = run.last().expect("a run has a node");
            insert_bilingual(last, &source, &translation);
        } else {
            run[0].insert_before(&translation);
            run.iter().for_each(NodeRef::remove_from_parent);
        }
    }
    root.inner_html().to_string()
}

fn insert_bilingual(last: &NodeRef, source: &str, translation: &NodeRef) {
    let tree = last.tree;
    let wrapper = tree.new_element("span");
    let source = source.trim();
    let normalized = normalize_whitespace(source);
    // Match the extension's length threshold in UTF-16 units, including for emoji.
    let inline = !source.contains(['\r', '\n'])
        && normalized.encode_utf16().count() <= 24
        && normalized.split(' ').count() <= 4;
    let separator = if inline {
        wrapper.set_attr("data-yanrr-translation", "inline");
        wrapper.append_child(translation);
        tree.new_text("\u{2002}")
    } else {
        wrapper.set_attr("data-yanrr-translation", "block");
        let inner = tree.new_element("span");
        inner.append_child(translation);
        wrapper.append_child(&inner);
        tree.new_element("br")
    };
    last.insert_after(&separator);
    separator.insert_after(&wrapper);
}

/// The runs under `root` that have text: sibling text and inline elements between the elements that end them.
fn runs<'a>(root: &NodeRef<'a>) -> impl Iterator<Item = (Vec<NodeRef<'a>>, String)> {
    enum Step<'a> {
        Enter(NodeRef<'a>),
        Leave,
    }
    let holding = holding(root);
    let ends_run = |node: &NodeRef| node.is_element() && (ends(node) || holding.contains(&node.id));
    let (mut found, mut run) = (Vec::new(), Vec::new());
    // A stack rather than recursion, so that deeply nested markup can't exhaust the thread's.
    let mut steps: Vec<Step> = root.children_it(true).map(Step::Enter).collect();
    while let Some(step) = steps.pop() {
        match step {
            Step::Enter(node) if !ends_run(&node) => run.push(node),
            Step::Enter(node) => {
                found.push(std::mem::take(&mut run));
                if !kept(&node) {
                    steps.push(Step::Leave);
                    steps.extend(node.children_it(true).map(Step::Enter));
                }
            }
            Step::Leave => found.push(std::mem::take(&mut run)),
        }
    }
    found.push(run);
    found.into_iter().filter_map(|run| {
        let source: String = run.iter().map(|node| node.text().to_string()).collect();
        (!source.trim().is_empty()).then_some((run, source))
    })
}

/// Whether `node` ends a run: a block, line break, media, code or what is never shown.
fn ends(node: &NodeRef) -> bool {
    named(node, BLOCKS) || named(node, MEDIA) || named(node, HIDDEN)
}

/// Whether the text inside `node` is left as it is.
fn kept(node: &NodeRef) -> bool {
    named(node, MEDIA) || named(node, HIDDEN) || named(node, CODE)
}

/// The nodes under `root` holding an element that ends a run, so that they end runs too. Each is found once, from
/// the inside out, which keeps deeply nested markup from taking quadratic time.
fn holding(root: &NodeRef) -> HashSet<NodeId> {
    let mut holding = HashSet::new();
    for node in root.descendants_it().filter(ends) {
        for ancestor in node.ancestors_it(None) {
            if !holding.insert(ancestor.id) {
                break;
            }
        }
    }
    holding
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: &str = r#"Intro <b>text</b><p>One <a href="/a">link</a>.</p><ul><li>Item<ul><li>Sub</li></ul></li></ul>Line 1<br>Line 2<img src="a.png"><pre>code</pre>"#;

    #[test]
    fn runs_are_translated_around_markup_media_and_code() {
        let texts = texts(HTML);
        assert_eq!(
            texts,
            ["Intro text", "One link.", "Item", "Sub", "Line 1", "Line 2"]
        );
        let translations: Vec<_> = texts.iter().map(|text| text.to_uppercase()).collect();

        assert_eq!(
            translated(HTML, &translations, false),
            r#"INTRO TEXT<p>ONE LINK.</p><ul><li>ITEM<ul><li>SUB</li></ul></li></ul>LINE 1<br>LINE 2<img src="a.png"><pre>code</pre>"#
        );
        assert_eq!(
            translated(HTML, &translations, true),
            concat!(
                "Intro <b>text</b>\u{2002}<span data-yanrr-translation=\"inline\">INTRO TEXT</span>",
                "<p>One <a href=\"/a\">link</a>.\u{2002}<span data-yanrr-translation=\"inline\">ONE LINK.</span></p>",
                "<ul><li>Item\u{2002}<span data-yanrr-translation=\"inline\">ITEM</span>",
                "<ul><li>Sub\u{2002}<span data-yanrr-translation=\"inline\">SUB</span></li></ul></li></ul>",
                "Line 1\u{2002}<span data-yanrr-translation=\"inline\">LINE 1</span><br>",
                "Line 2\u{2002}<span data-yanrr-translation=\"inline\">LINE 2</span><img src=\"a.png\"><pre>code</pre>",
            )
        );
    }

    #[test]
    fn only_short_single_line_sources_keep_the_translation_inline() {
        for (source, placement) in [
            ("1234567890123456789012😀", "inline"),
            ("12345678901234567890123😀", "block"),
            ("\n  one   two <b>three</b> four  \n", "inline"),
            ("one two three four five", "block"),
            ("one\ntwo", "block"),
        ] {
            let html = translated(source, &["<b>译文 & more</b>".into()], true);
            let doc = Document::fragment(html);
            let wrapper = doc.select("span[data-yanrr-translation]");
            assert_eq!(
                wrapper.attr("data-yanrr-translation").as_deref(),
                Some(placement),
                "{source:?}"
            );
            assert_eq!(wrapper.text().as_ref(), "<b>译文 & more</b>");
        }
    }

    #[test]
    fn what_a_reader_does_not_see_is_left_as_it_is() {
        let html = "<title>Weekly</title><style>p { color: red }</style><p>Hello</p>";
        assert_eq!(texts(html), ["Hello"]);
        assert_eq!(
            translated(html, &["HELLO".into()], false),
            "<title>Weekly</title><style>p { color: red }</style><p>HELLO</p>"
        );
    }

    #[test]
    fn deeply_nested_markup_does_not_exhaust_the_stack() {
        let html = format!("{}<br>deep", "<span>".repeat(100_000));
        assert_eq!(texts(&html), ["deep"]);
        assert!(translated(&html, &["DEEP".into()], false).contains("<br>DEEP</span>"));
    }
}
