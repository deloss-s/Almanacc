//! vCard (RFC 6350 and its predecessors): reads the details that the app shows, and changes them
//! while everything else in the card stays as it is.

use almanacc_core::model::{Card, Detail, PostalAddress};
use chrono::NaiveDate;

use super::{
    dav::CARD,
    ics::{Component, escape, split, unescape},
};

/// The property with the user's own name of a detail. It shares a group with the detail.
const LABEL: &str = "X-ABLABEL";

/// A line such as `item1.EMAIL;TYPE=HOME:me@example.com`.
struct Line<'a> {
    group: &'a str,
    name: &'a str,
    params: &'a str,
    value: &'a str,
}

impl<'a> Line<'a> {
    fn read(line: &'a str) -> Self {
        let (name, property) = split(line);
        let (group, name) = name.split_once('.').unwrap_or(("", name));
        Self {
            group,
            name,
            params: property.params,
            value: property.value,
        }
    }

    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    /// The parameters as names and values. Old cards leave out the name `TYPE`.
    fn params(&self) -> impl Iterator<Item = (&'a str, &'a str)> {
        params(self.params)
    }

    fn param(&self, name: &str) -> Option<&'a str> {
        self.params()
            .find(|(found, _)| found.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    }
}

fn params(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut quoted = false;
    text.split(move |letter| {
        quoted ^= letter == '"';
        letter == ';' && !quoted
    })
    .filter(|param| !param.is_empty())
    .map(|param| param.split_once('=').unwrap_or(("TYPE", param)))
}

fn lines(card: &Component) -> impl Iterator<Item = Line<'_>> {
    card.lines().iter().map(|line| Line::read(line))
}

fn text(card: &Component, name: &str) -> String {
    let line = lines(card).find(|line| line.is(name));
    line.map_or_else(String::new, |line| unescape(line.value).trim().to_owned())
}

/// The parts of a value such as a name, which semicolons separate.
fn parts(value: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        if letter == ';' {
            parts.push(String::new());
            continue;
        }
        let part = parts.last_mut().expect("there is always one");
        part.push(letter);
        if letter == '\\' {
            part.extend(letters.next());
        }
    }
    parts
}

fn part(parts: &[String], index: usize) -> String {
    let part = parts.get(index).map(|part| unescape(part));
    part.unwrap_or_default().trim().to_owned()
}

/// Replaces some parts of `old` and keeps the others.
fn with_parts(old: &str, count: usize, new: &[(usize, &str)]) -> String {
    let mut parts = parts(old);
    if parts.len() < count {
        parts.resize(count, String::new());
    }
    for (index, text) in new {
        parts[*index] = escape(text);
    }
    parts.join(";")
}

fn label(card: &Component, line: &Line<'_>) -> String {
    if !line.group.is_empty()
        && let Some(own) = lines(card).find(|other| other.is(LABEL) && other.group == line.group)
    {
        // Apple marks its standard names like this: `_$!<Home>!$_`.
        let name = unescape(own.value);
        let name = name
            .strip_prefix("_$!<")
            .and_then(|name| name.strip_suffix(">!$_"))
            .map_or_else(|| name.trim().to_owned(), str::to_lowercase);
        if !name.is_empty() {
            return name;
        }
    }
    let types: Vec<_> = line
        .params()
        .filter(|(name, _)| name.eq_ignore_ascii_case("TYPE"))
        .flat_map(|(_, value)| value.trim_matches('"').split(','))
        .map(str::to_lowercase)
        .collect();
    ["cell", "fax", "pager", "home", "work", "main"]
        .into_iter()
        .find(|known| types.iter().any(|found| found == known))
        .map_or("", |known| if known == "cell" { "mobile" } else { known })
        .to_owned()
}

fn detail(card: &Component, line: &Line<'_>) -> Detail {
    let value = unescape(line.value);
    let value = value.trim();
    let bare = value.strip_prefix("tel:").or(value.strip_prefix("mailto:"));
    Detail {
        label: label(card, line),
        value: bare.unwrap_or(value).to_owned(),
    }
}

fn address(card: &Component, line: &Line<'_>) -> PostalAddress {
    let parts = parts(line.value);
    PostalAddress {
        label: label(card, line),
        street: part(&parts, 2),
        city: part(&parts, 3),
        region: part(&parts, 4),
        postal_code: part(&parts, 5),
        country: part(&parts, 6),
    }
}

fn birthday(line: &Line<'_>) -> Option<String> {
    let value = line.value.split('T').next()?.trim();
    let is_yearless = value.starts_with("--");
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    let digits = if is_yearless {
        // 2000 had a 29 February.
        format!("2000{digits}")
    } else {
        digits
    };
    let date = NaiveDate::parse_from_str(&digits, "%Y%m%d").ok()?;
    let omitted = line.param("X-APPLE-OMIT-YEAR");
    if is_yearless || omitted.is_some_and(|year| digits.starts_with(year)) {
        return Some(date.format("--%m-%d").to_string());
    }
    Some(date.to_string())
}

/// Returns `None` for a card that is not about a person or company, but a group of cards.
pub fn read(card: &Component) -> Option<Card> {
    let kind = |name| text(card, name).eq_ignore_ascii_case("group");
    if card.name != CARD || kind("KIND") || kind("X-ADDRESSBOOKSERVER-KIND") {
        return None;
    }
    let find = |name: &'static str| lines(card).filter(move |line| line.is(name));
    let name = find("N")
        .next()
        .map_or_else(Vec::new, |line| parts(line.value));
    let company = find("ORG")
        .next()
        .map_or_else(Vec::new, |line| parts(line.value));
    let mut found = Card {
        family_name: part(&name, 0),
        given_name: part(&name, 1),
        middle_name: part(&name, 2),
        company: part(&company, 0),
        job_title: text(card, "TITLE"),
        emails: find("EMAIL").map(|line| detail(card, &line)).collect(),
        phones: find("TEL").map(|line| detail(card, &line)).collect(),
        addresses: find("ADR").map(|line| address(card, &line)).collect(),
        birthday: find("BDAY").next().and_then(|line| birthday(&line)),
        notes: text(card, "NOTE"),
    };
    let shown = text(card, "FN");
    let is_nameless =
        found.family_name.is_empty() && found.given_name.is_empty() && found.middle_name.is_empty();
    let is_known = shown == found.company
        || found.emails.iter().any(|email| email.value == shown)
        || found.phones.iter().any(|phone| phone.value == shown);
    if is_nameless && !is_known {
        found.given_name = shown;
    }
    found.tidy();
    Some(found)
}

/// Replaces the value of a property, or adds or removes it.
fn set(card: &mut Component, name: &str, value: &str) {
    let position = lines(card).position(|line| line.is(name));
    let lines = card.lines_mut();
    match position {
        Some(at) if value.is_empty() => {
            lines.remove(at);
        }
        Some(at) => {
            let before = lines[at].len() - Line::read(&lines[at]).value.len();
            let start = lines[at][..before].to_owned();
            lines[at] = start + value;
        }
        None if value.is_empty() => {}
        None => lines.push(format!("{name}:{value}")),
    }
}

/// Other apps can mark one detail as the preferred one. If a card does so, the mark goes to the
/// first detail.
fn prefer_first(new: &mut [Option<String>]) {
    let is_mark = |name: &str, value: &str| {
        name.eq_ignore_ascii_case("PREF")
            || name.eq_ignore_ascii_case("TYPE") && value.eq_ignore_ascii_case("pref")
    };
    let mut mark = None;
    for text in new.iter_mut().flatten() {
        let line = Line::read(text);
        let mut own = None;
        let mut kept = String::new();
        for (name, value) in line.params() {
            // `TYPE` can have several values.
            let quote = if value.starts_with('"') { "\"" } else { "" };
            let parts = value.trim_matches('"').split(',');
            let is_type = name.eq_ignore_ascii_case("TYPE");
            let (marks, others): (Vec<_>, Vec<_>) = if is_type {
                parts.partition(|part| is_mark(name, part))
            } else if is_mark(name, value) {
                (vec![value], Vec::new())
            } else {
                (Vec::new(), vec![value.trim_matches('"')])
            };
            if let Some(found) = marks.first() {
                own = Some(format!(";{name}={found}"));
            }
            if !others.is_empty() {
                kept += &format!(";{name}={quote}{}{quote}", others.join(","));
            }
        }
        if own.is_some() {
            let start = text.len() - line.value.len() - 1 - line.params.len();
            *text = format!("{}{kept}:{}", &text[..start], line.value);
            mark = mark.or(own);
        }
    }
    if let (Some(mark), Some(Some(first))) = (mark, new.first_mut()) {
        let at = first.len() - Line::read(first).value.len() - 1;
        first.insert_str(at, &mark);
    }
}

/// Makes the details called `name` those in `wanted`. Lines of details that stay are not touched.
fn set_details<T: PartialEq>(
    card: &mut Component,
    name: &str,
    wanted: &[T],
    read: impl Fn(&Component, &Line<'_>) -> T,
    label: impl Fn(&T) -> &str,
    // Gets the value until now.
    write: impl Fn(&T, &str) -> String,
) {
    let old: Vec<String> = card
        .lines()
        .iter()
        .filter(|line| Line::read(line).is(name))
        .cloned()
        .collect();
    let mut left: Vec<(String, T)> = old
        .iter()
        .map(|line| (line.clone(), read(card, &Line::read(line))))
        .collect();
    let mut new: Vec<Option<String>> = wanted
        .iter()
        .map(|item| {
            let same = left.iter().position(|(_, old)| old == item)?;
            Some(left.remove(same).0)
        })
        .collect();
    let mut labels = Vec::new();
    for (line, item) in new.iter_mut().zip(wanted) {
        if line.is_some() {
            continue;
        }
        let similar = left.iter().position(|(_, old)| label(old) == label(item));
        if let Some(similar) = similar {
            let (text, _) = left.remove(similar);
            let old = Line::read(&text);
            let group = if old.group.is_empty() {
                String::new()
            } else {
                format!("{}.", old.group)
            };
            // The new value is no address of the web.
            let params: String = params(old.params)
                .filter(|(param, _)| !param.eq_ignore_ascii_case("VALUE"))
                .map(|(param, value)| format!(";{param}={value}"))
                .collect();
            *line = Some(format!("{group}{name}{params}:{}", write(item, old.value)));
            continue;
        }
        let value = write(item, "");
        let kind = match label(item) {
            "" | "other" => Some(""),
            "mobile" => Some(";TYPE=CELL"),
            "home" => Some(";TYPE=HOME"),
            "work" => Some(";TYPE=WORK"),
            "fax" => Some(";TYPE=FAX"),
            "pager" => Some(";TYPE=PAGER"),
            "main" => Some(";TYPE=MAIN"),
            _ => None,
        };
        *line = Some(if let Some(kind) = kind {
            format!("{name}{kind}:{value}")
        } else {
            let group = (1..)
                .map(|number| format!("item{number}"))
                .find(|group| {
                    lines(card).all(|line| line.group != group)
                        && labels.iter().all(|(used, _)| used != group)
                })
                .expect("numbers do not end");
            let line = format!("{group}.{name}:{value}");
            labels.push((group, escape(label(item))));
            line
        });
    }
    prefer_first(&mut new);
    // What was said about a detail goes with it.
    let gone: Vec<_> = left
        .iter()
        .map(|(line, _)| Line::read(line).group.to_owned())
        .filter(|group| !group.is_empty())
        .collect();
    let first = lines(card).position(|line| line.is(name));
    let first = first.unwrap_or(card.lines().len());
    let all = card.lines_mut();
    let mut index = 0;
    let mut at = first;
    all.retain(|text| {
        let line = Line::read(text);
        let is_extra = line.name.len() >= 4 && line.name[..4].eq_ignore_ascii_case("X-AB");
        let keep = !line.is(name) && !(is_extra && gone.iter().any(|group| group == line.group));
        if !keep && index < first {
            at -= 1;
        }
        index += 1;
        keep
    });
    let labels = labels
        .into_iter()
        .map(|(group, label)| format!("{group}.X-ABLabel:{label}"));
    let new: Vec<_> = new.into_iter().flatten().chain(labels).collect();
    all.splice(at..at, new);
}

/// Changes what is different between `base` and `wanted`.
pub fn edit(card: &mut Component, base: &Card, wanted: &Card) {
    let value = |card: &Component, name: &str| {
        let line = lines(card).find(|line| line.is(name));
        line.map_or_else(String::new, |line| line.value.to_owned())
    };
    let name = |card: &Card| {
        (
            card.given_name.clone(),
            card.middle_name.clone(),
            card.family_name.clone(),
        )
    };
    if name(base) != name(wanted) {
        let new = [
            (0, wanted.family_name.as_str()),
            (1, wanted.given_name.as_str()),
            (2, wanted.middle_name.as_str()),
        ];
        let name = with_parts(&value(card, "N"), 5, &new);
        set(card, "N", &name);
    }
    if base.title() != wanted.title() {
        let name = parts(&value(card, "N"));
        let shown = [part(&name, 3), wanted.title(), part(&name, 4)];
        let shown: Vec<_> = shown.into_iter().filter(|text| !text.is_empty()).collect();
        set(card, "FN", &escape(&shown.join(" ")));
    }
    if base.company != wanted.company {
        let company = with_parts(&value(card, "ORG"), 1, &[(0, &wanted.company)]);
        let is_empty = company.trim_matches(';').is_empty();
        set(card, "ORG", if is_empty { "" } else { &company });
    }
    if base.job_title != wanted.job_title {
        set(card, "TITLE", &escape(&wanted.job_title));
    }
    if base.notes != wanted.notes {
        set(card, "NOTE", &escape(&wanted.notes));
    }
    if base.birthday != wanted.birthday {
        // Parameters about the old day do not fit the new one.
        set(card, "BDAY", "");
        let birthday = wanted.birthday.clone().unwrap_or_default();
        let is_new = value(card, "VERSION").starts_with('4');
        let birthday = match birthday.strip_prefix("--") {
            Some(day) if is_new => format!("--{}", day.replace('-', "")),
            None if is_new => birthday.replace('-', ""),
            _ => birthday,
        };
        set(card, "BDAY", &birthday);
    }
    let plain = |detail: &Detail, _: &str| escape(&detail.value);
    if base.emails != wanted.emails {
        set_details(
            card,
            "EMAIL",
            &wanted.emails,
            detail,
            |item| &item.label,
            plain,
        );
    }
    if base.phones != wanted.phones {
        set_details(
            card,
            "TEL",
            &wanted.phones,
            detail,
            |item| &item.label,
            plain,
        );
    }
    if base.addresses != wanted.addresses {
        let write = |item: &PostalAddress, old: &str| {
            let new = [
                (2, item.street.as_str()),
                (3, item.city.as_str()),
                (4, item.region.as_str()),
                (5, item.postal_code.as_str()),
                (6, item.country.as_str()),
            ];
            with_parts(old, 7, &new)
        };
        set_details(
            card,
            "ADR",
            &wanted.addresses,
            address,
            |item| &item.label,
            write,
        );
    }
}

/// A new card.
pub fn create(id: &str, wanted: &Card) -> Component {
    let mut card = Component::new(CARD);
    card.add("VERSION", "", "3.0");
    card.add("PRODID", "", "-//Almanacc//EN");
    card.add("UID", "", id);
    // Some programs insist on it, even for a company.
    card.add("N", "", ";;;;");
    edit(&mut card, &Card::default(), wanted);
    card
}

/// Finds all cards in a file. Cards of version 2.1 are brought into the form of 3.0.
pub fn parse_all(text: &str) -> Vec<Component> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut found = Vec::new();
    let mut current: Option<Vec<String>> = None;
    let mut lines = text.split(['\n', '\r']);
    while let Some(line) = lines.next() {
        let tidy = line.trim();
        if tidy.eq_ignore_ascii_case("BEGIN:VCARD") {
            current = Some(Vec::new());
            continue;
        }
        let Some(card) = &mut current else {
            continue;
        };
        if tidy.eq_ignore_ascii_case("END:VCARD") {
            let body = card.join("\n");
            let whole = format!("BEGIN:VCARD\n{body}\nEND:VCARD\n");
            found.extend(Component::parse(&whole).map(modern).map(complete));
            current = None;
            continue;
        }
        let mut line = line.to_owned();
        if !line.starts_with([' ', '\t']) && is_quoted_printable(&line) {
            while line.ends_with('=') {
                line.pop();
                let Some(next) = lines.next() else {
                    break;
                };
                line.push_str(next);
            }
            line = decoded(&line);
        }
        card.push(line);
    }
    found
}

fn is_quoted_printable(line: &str) -> bool {
    let line = Line::read(line);
    line.params()
        .any(|(_, value)| value.eq_ignore_ascii_case("QUOTED-PRINTABLE"))
}

fn decoded(line: &str) -> String {
    let start = line.len() - Line::read(line).value.len();
    let bytes = line.as_bytes()[start..].to_vec();
    let mut value = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let code = bytes
            .get(index + 1..index + 3)
            .filter(|_| bytes[index] == b'=')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        value.push(code.unwrap_or(bytes[index]));
        index += if code.is_some() { 3 } else { 1 };
    }
    let value = String::from_utf8_lossy(&value).replace('\r', "");
    let read = Line::read(line);
    let params: String = read
        .params()
        .filter(|(name, value)| {
            !name.eq_ignore_ascii_case("CHARSET") && !value.eq_ignore_ascii_case("QUOTED-PRINTABLE")
        })
        .map(|(name, value)| format!(";{name}={value}"))
        .collect();
    let group = if read.group.is_empty() { "" } else { "." };
    let value = value.replace('\n', "\\n");
    format!("{}{group}{}{params}:{value}", read.group, read.name)
}

fn modern(mut card: Component) -> Component {
    if text(&card, "VERSION") != "2.1" {
        return card;
    }
    for text in card.lines_mut() {
        let line = Line::read(text);
        if line.params.is_empty() {
            continue;
        }
        let params: String = line
            .params()
            .map(|(name, value)| {
                if value.eq_ignore_ascii_case("BASE64") {
                    ";ENCODING=b".to_owned()
                } else {
                    format!(";{name}={value}")
                }
            })
            .collect();
        let start = text.len() - line.value.len() - 1 - line.params.len();
        *text = format!("{}{params}:{}", &text[..start], line.value);
    }
    set(&mut card, "VERSION", "3.0");
    card
}

/// Adds the names without which servers refuse a card.
fn complete(mut card: Component) -> Component {
    let has = |name: &str| lines(&card).any(|line| line.is(name));
    let (has_name, has_title) = (has("N"), has("FN"));
    if !has_title && let Some(found) = read(&card) {
        set(&mut card, "FN", &escape(&found.title()));
    }
    if !has_name {
        set(&mut card, "N", ";;;;");
    }
    card
}

/// Gives a card another identifier.
pub fn set_id(card: &mut Component, id: &str) {
    set(card, "UID", id);
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPLE: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Berg;Anna;Maria;Dr.;\r\n\
        FN:Dr. Anna Maria Berg\r\nORG:Nordlicht\\, Inc.;Design;\r\nX-MINE:yes\r\n\
        item1.EMAIL;type=INTERNET;type=pref:anna@example.com\r\nitem1.X-ABLabel:Boat\r\n\
        EMAIL;type=INTERNET;type=WORK:a.berg@example.com\r\n\
        TEL;type=CELL;type=VOICE:+46 1\r\n\
        item2.ADR;type=HOME:;Floor 2;Main street 1\\; back;Lund;;222;Sweden\r\n\
        item2.X-ABADR:se\r\nBDAY;X-APPLE-OMIT-YEAR=1604:1604-02-29\r\n\
        PHOTO;ENCODING=b;TYPE=JPEG:AAAA\r\nEND:VCARD\r\n";

    fn detail_of(label: &str, value: &str) -> Detail {
        Detail {
            label: label.into(),
            value: value.into(),
        }
    }

    #[test]
    fn a_card_keeps_what_is_not_changed() {
        let mut card = Component::parse(APPLE).unwrap();
        let before = read(&card).unwrap();
        assert_eq!(before.title(), "Anna Maria Berg");
        assert_eq!(before.company, "Nordlicht, Inc.");
        assert_eq!(before.emails[0], detail_of("Boat", "anna@example.com"));
        assert_eq!(before.emails[1].label, "work");
        assert_eq!(before.phones, [detail_of("mobile", "+46 1")]);
        assert_eq!(before.addresses[0].street, "Main street 1; back");
        assert_eq!(before.birthday.as_deref(), Some("--02-29"));

        let mut after = before.clone();
        after.family_name = "Holm".into();
        after.company = String::new();
        after.emails = vec![
            detail_of("work", "holm@example.com"),
            detail_of("Cabin; north", "cabin@example.com"),
        ];
        after.phones.push(detail_of("home", "+46 2"));
        after.addresses[0].city = "Malmö".into();
        after.birthday = Some("1990-05-01".into());
        after.notes = "Two\nlines".into();
        edit(&mut card, &before, &after);
        assert_eq!(read(&card).unwrap(), after);
        let text = card.write();
        for line in [
            "N:Holm;Anna;Maria;Dr.;",
            "FN:Dr. Anna Maria Holm",
            "ORG:;Design;",
            "X-MINE:yes",
            "EMAIL;type=INTERNET;type=WORK:holm@example.com",
            "item3.EMAIL:cabin@example.com",
            "TEL;type=CELL;type=VOICE:+46 1",
            "item2.ADR;type=HOME:;Floor 2;Main street 1\\; back;Malmö;;222;Sweden",
            "item2.X-ABADR:se",
            "PHOTO;ENCODING=b;TYPE=JPEG:AAAA",
            "BDAY:1990-05-01",
        ] {
            assert!(text.contains(&format!("{line}\r\n")), "{line}\n{text}");
        }
        assert!(!text.contains("Boat") && !text.contains("anna@"), "{text}");
    }

    #[test]
    fn another_order_is_written_and_moves_the_mark_of_the_first() {
        let text = APPLE.replace(
            "type=CELL;type=VOICE:+46 1",
            "TYPE=\"cell,pref\":+46 1\r\nTEL:+46 2",
        );
        let mut card = Component::parse(&text).unwrap();
        let before = read(&card).unwrap();
        let mut after = before.clone();
        after.emails.reverse();
        after.phones.reverse();
        edit(&mut card, &before, &after);
        assert_eq!(read(&card).unwrap(), after);
        let text = card.write();
        for lines in [
            "EMAIL;type=INTERNET;type=WORK;type=pref:a.berg@example.com\r\n\
             item1.EMAIL;type=INTERNET:anna@example.com\r\n",
            "TEL;TYPE=pref:+46 2\r\nTEL;TYPE=\"cell\":+46 1\r\n",
            "item1.X-ABLabel:Boat\r\n",
        ] {
            assert!(text.contains(lines), "{lines}\n{text}");
        }
    }

    #[test]
    fn a_new_card_reads_back_the_same() {
        let card = Card {
            company: "Bakery; Sons".into(),
            phones: vec![detail_of("", "1"), detail_of("Night bell", "2")],
            birthday: Some("--12-24".into()),
            ..Card::default()
        };
        let new = create("x", &card);
        assert!(new.write().contains("FN:Bakery\\; Sons\r\n"));
        let again = Component::parse(&new.write()).unwrap();
        assert_eq!(read(&again), Some(card));
    }

    #[test]
    fn files_of_old_phones_are_understood() {
        let file = "\u{feff}BEGIN:VCARD\nVERSION:2.1\n\
            N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=D0=98=D0=B2=\n=D0=B0=D0=BD;=D0=AF;;;\n\
            TEL;CELL;PREF:+7 1\nPHOTO;ENCODING=BASE64;JPEG:AAAA\n BBBB\n\nEND:VCARD\nrubbish\n\
            begin:vcard\nVERSION:4.0\nFN:Bo\nTEL;VALUE=uri;TYPE=\"home,voice\":tel:+1-2\nend:vcard\n\
            BEGIN:VCARD\nVERSION:3.0\nFN:Friends\nX-ADDRESSBOOKSERVER-KIND:group\nEND:VCARD\n";
        let found = parse_all(file);
        let cards: Vec<_> = found.iter().filter_map(read).collect();
        assert_eq!((found.len(), cards.len()), (3, 2));
        assert_eq!(cards[0].title(), "Я Иван");
        assert_eq!(cards[0].phones, [detail_of("mobile", "+7 1")]);
        let text = found[0].write();
        assert!(
            text.contains("PHOTO;ENCODING=b;TYPE=JPEG:AAAABBBB"),
            "{text}"
        );
        assert!(text.contains("VERSION:3.0") && text.contains("FN:Я Иван"));
        assert_eq!(cards[1].phones, [detail_of("home", "+1-2")]);
        assert!(parse_all("nothing").is_empty());
    }
}
