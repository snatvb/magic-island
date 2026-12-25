use std::borrow::{Borrow, Cow};
use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Text<'a>(#[serde(borrow)] Cow<'a, str>);

impl Text<'_> {
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    pub(super) fn into_owned(self) -> String {
        self.0.into_owned()
    }
}

impl Borrow<str> for Text<'_> {
    fn borrow(&self) -> &str {
        &self.0
    }
}

pub(super) enum Content<'a> {
    Text(Cow<'a, str>),
    Blocks(Vec<Block<'a>>),
    Other,
}

#[derive(Deserialize)]
pub(super) struct Block<'a>(#[serde(borrow)] BTreeMap<Text<'a>, &'a RawValue>);

impl<'a> Content<'a> {
    pub(super) fn read(raw: Option<&'a RawValue>) -> Content<'a> {
        match raw {
            Some(array) if array.get().starts_with('[') => {
                Content::Blocks(blocks(array).into_iter().flatten().collect())
            }
            Some(other) => string(other).map_or(Content::Other, Content::Text),
            None => Content::Other,
        }
    }

    pub(super) fn texts(&self) -> Vec<Cow<'_, str>> {
        match self {
            Content::Text(text) => vec![Cow::Borrowed(text.as_ref())],
            Content::Blocks(blocks) => blocks
                .iter()
                .filter(|block| block.is("text"))
                .filter_map(Block::text)
                .collect(),
            Content::Other => Vec::new(),
        }
    }

    pub(super) fn has_tool_result(&self) -> bool {
        matches!(self, Content::Blocks(blocks) if blocks.iter().any(|block| block.is("tool_result")))
    }
}

impl<'a> Block<'a> {
    fn field(&self, name: &str) -> Option<&'a RawValue> {
        self.0.get(name).copied()
    }

    pub(super) fn is(&self, kind: &str) -> bool {
        self.field("type")
            .and_then(string)
            .is_some_and(|written| written == kind)
    }

    pub(super) fn text(&self) -> Option<Cow<'a, str>> {
        self.field("text").and_then(string)
    }

    pub(super) fn failed(&self) -> bool {
        self.field("is_error")
            .is_some_and(|flag| flag.get() == "true")
    }

    pub(super) fn first_result_text(&self, wanted: impl Fn(&str) -> bool) -> Option<Cow<'a, str>> {
        let content = self.field("content")?;
        let written = if content.get().starts_with('[') {
            blocks(content).into_iter().next()??.field("text")?
        } else {
            content
        };
        wanted(written.get()).then(|| string(written)).flatten()
    }
}

fn string(raw: &RawValue) -> Option<Cow<'_, str>> {
    let text: Text<'_> = serde_json::from_str(raw.get()).ok()?;
    Some(text.0)
}

fn blocks(array: &RawValue) -> Vec<Option<Block<'_>>> {
    serde_json::from_str(array.get()).unwrap_or_else(|_| blocks_among_odd_elements(array))
}

fn blocks_among_odd_elements(array: &RawValue) -> Vec<Option<Block<'_>>> {
    let elements: Vec<&RawValue> = serde_json::from_str(array.get()).unwrap_or_default();
    elements
        .into_iter()
        .map(|element| serde_json::from_str(element.get()).ok())
        .collect()
}
