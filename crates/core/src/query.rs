//! The search language: words and operators such as `from:anna is:unread before:2026-05-01`.

/// One condition. A message must meet all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Term {
    /// Words that appear anywhere. The last one may be incomplete.
    Words(Vec<String>),
    From(String),
    To(String),
    Subject(String),
    HasAttachment,
    Unread(bool),
    Starred,
    /// Name of a mailbox or folder, in lower case.
    In(String),
    /// Dates as `YYYY-MM-DD`, in the local time zone.
    Before(String),
    After(String),
}

/// Reads what the user typed. Anything that is not an operator is searched as text.
pub fn parse(text: &str) -> Vec<Term> {
    let mut terms = Vec::new();
    let mut words = Vec::new();
    for token in tokens(text) {
        match operator(token) {
            Some(term) => terms.push(term),
            None => words.push(token.trim_matches('"').to_owned()),
        }
    }
    if !words.is_empty() {
        terms.push(Term::Words(words));
    }
    terms
}

fn operator(token: &str) -> Option<Term> {
    let (name, value) = token.split_once(':')?;
    let value = value.trim_matches('"');
    let text = || (!value.trim().is_empty()).then(|| value.to_owned());
    let date = || is_date(value).then(|| value.to_owned());
    match (name.to_lowercase().as_str(), value.to_lowercase().as_str()) {
        ("from", _) => text().map(Term::From),
        ("to", _) => text().map(Term::To),
        ("subject", _) => text().map(Term::Subject),
        ("has", "attachment" | "attachments") => Some(Term::HasAttachment),
        ("is", "unread") => Some(Term::Unread(true)),
        ("is", "read") => Some(Term::Unread(false)),
        ("is", "starred") => Some(Term::Starred),
        ("in", place) => text().map(|_| Term::In(place.into())),
        ("before", _) => date().map(Term::Before),
        ("after", _) => date().map(Term::After),
        _ => None,
    }
}

/// Splits at spaces, except inside quotes.
fn tokens(text: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    text.split(move |character: char| {
        if character == '"' {
            quoted = !quoted;
        }
        character.is_whitespace() && !quoted
    })
    .filter(|token| token.chars().any(|c| c != '"'))
}

fn is_date(value: &str) -> bool {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok() && value.len() == 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_operators_and_words() {
        assert_eq!(
            parse("from:anna report \"next week\" is:unread before:2026-05-01 IN:Archive"),
            [
                Term::From("anna".into()),
                Term::Unread(true),
                Term::Before("2026-05-01".into()),
                Term::In("archive".into()),
                Term::Words(vec!["report".into(), "next week".into()]),
            ]
        );
    }

    #[test]
    fn everything_else_is_text() {
        for text in [
            "is:maybe",
            "before:soon",
            "before:2026-02-31",
            "12:30",
            "from:",
        ] {
            assert_eq!(parse(text), [Term::Words(vec![text.into()])], "{text}");
        }
        for text in ["", "  ", "\"", "\"\""] {
            assert!(parse(text).is_empty(), "{text}");
        }
    }
}
