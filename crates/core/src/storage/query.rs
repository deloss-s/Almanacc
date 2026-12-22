//! Turns a search into SQL conditions on the table alias `x`.

use crate::{
    model::mailbox,
    query::{Term, parse},
};

/// Conditions, with the values for `?` in order.
pub(super) struct Search {
    pub conditions: Vec<&'static str>,
    pub values: Vec<String>,
}

const MATCH: &str = "x.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?)";
// SQLite reads the date as the start of the day in the local time zone.
const BEFORE: &str = "x.received_at < CAST(strftime('%s', ?, 'utc') AS INTEGER)";
const AFTER: &str = "x.received_at >= CAST(strftime('%s', ?, 'utc') AS INTEGER)";

/// Returns `None` when the text asks for nothing.
pub(super) fn search(text: &str) -> Option<Search> {
    let terms = parse(text);
    if terms.is_empty() {
        return None;
    }
    let mut search = Search {
        conditions: Vec::new(),
        values: Vec::new(),
    };
    let mut everywhere = true;
    for term in terms {
        let column =
            |columns: &str, value: &str| Some(format!("{{{columns}}} : {}*", quote(value)));
        let (condition, value) = match term {
            Term::Words(words) => {
                let words: Vec<_> = words.iter().map(|word| quote(word)).collect();
                (MATCH, Some(format!("{}*", words.join(" "))))
            }
            Term::From(value) => (MATCH, column("sender_name sender_address", &value)),
            Term::To(value) => (MATCH, column("recipients", &value)),
            Term::Subject(value) => (MATCH, column("subject", &value)),
            Term::HasAttachment => (
                "EXISTS (SELECT 1 FROM json_each(x.attachments) WHERE value ->> 'content_id' IS NULL)",
                None,
            ),
            Term::Unread(true) => ("x.unread", None),
            Term::Unread(false) => ("NOT x.unread", None),
            Term::Starred => ("x.starred", None),
            Term::In(place) if place == mailbox::STARRED => ("x.starred", None),
            Term::In(place) => {
                everywhere = false;
                ("lower(replace(x.mailbox, 'folder:', '')) = ?", Some(place))
            }
            Term::Before(date) => (BEFORE, Some(date)),
            Term::After(date) => (AFTER, Some(date)),
        };
        search.conditions.push(condition);
        search.values.extend(value);
    }
    if everywhere {
        search.conditions.push("x.mailbox NOT IN ('spam', 'trash')");
    }
    Some(search)
}

/// User input is never read as FTS5 syntax.
fn quote(word: &str) -> String {
    format!("\"{}\"", word.replace('"', "\"\""))
}
