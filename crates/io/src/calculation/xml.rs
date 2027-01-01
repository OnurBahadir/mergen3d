//! Tags and text of an XML file one after another: what reading
//! `vasprun.xml` needs, and no more. A file cut short ends where it ends.

/// A piece of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// `<name attributes>`; for `<name/>` an [`Event::End`] follows.
    Start {
        name: &'a str,
        attributes: &'a str,
    },
    End(&'a str),
    /// Text between tags that is not blank, trimmed.
    Text(&'a str),
}

/// Goes through the events of a text.
pub struct Events<'a> {
    rest: &'a str,
    /// The name of a `<name/>` whose end has not been given yet.
    closing: Option<&'a str>,
}

impl<'a> Events<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { rest: text, closing: None }
    }

    /// Passes everything up to the end of the element `name`, whose start
    /// was the last event; elements within it must have other names.
    pub fn pass(&mut self, name: &str) {
        if self.closing.take().is_some() {
            return;
        }
        let end = format!("</{name}>");
        self.rest = match self.rest.find(&end) {
            Some(at) => &self.rest[at + end.len()..],
            None => "",
        };
    }

    /// The text of the element whose start was the last event, up to the
    /// next tag.
    pub fn text(&mut self) -> &'a str {
        if self.closing.is_some() {
            return "";
        }
        let end = self.rest.find('<').unwrap_or(self.rest.len());
        let text = &self.rest[..end];
        self.rest = &self.rest[end..];
        text
    }
}

impl<'a> Iterator for Events<'a> {
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        if let Some(name) = self.closing.take() {
            return Some(Event::End(name));
        }
        loop {
            let open = self.rest.find('<')?;
            let text = self.rest[..open].trim();
            if !text.is_empty() {
                self.rest = &self.rest[open..];
                return Some(Event::Text(text));
            }
            let tag = &self.rest[open + 1..];
            if let Some(comment) = tag.strip_prefix("!--") {
                self.rest = comment.find("-->").map_or("", |at| &comment[at + 3..]);
                continue;
            }
            let end = tag.find('>')?;
            let inner = &tag[..end];
            self.rest = &tag[end + 1..];
            if inner.starts_with(['?', '!']) {
                continue;
            }
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Event::End(name.trim()));
            }
            let (inner, empty) = match inner.strip_suffix('/') {
                Some(inner) => (inner, true),
                None => (inner, false),
            };
            let at = inner.find(char::is_whitespace).unwrap_or(inner.len());
            let (name, attributes) = (&inner[..at], inner[at..].trim());
            if empty {
                self.closing = Some(name);
            }
            return Some(Event::Start { name, attributes });
        }
    }
}

/// The value of an attribute: `name="forces"`.
pub fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attributes;
    while let Some(at) = rest.find('=') {
        let key = rest[..at].trim();
        let value = rest[at + 1..].trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let end = value[1..].find(quote)? + 1;
        if key == name {
            return Some(value[1..end].trim());
        }
        rest = &value[end + 1..];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_text_and_attributes() {
        let text = "<?xml version=\"1.0\"?>\n<!-- a <b> -->\n<a x='1' name=\"two words\">\n \
                    <b/> 3.5 <c>t</c></a>";
        let events: Vec<Event> = Events::new(text).collect();
        assert_eq!(
            events,
            [
                Event::Start { name: "a", attributes: "x='1' name=\"two words\"" },
                Event::Start { name: "b", attributes: "" },
                Event::End("b"),
                Event::Text("3.5"),
                Event::Start { name: "c", attributes: "" },
                Event::Text("t"),
                Event::End("c"),
                Event::End("a"),
            ]
        );
        let Event::Start { attributes, .. } = events[0] else { panic!() };
        assert_eq!(attribute(attributes, "name"), Some("two words"));
        assert_eq!(attribute(attributes, "x"), Some("1"));
        assert_eq!(attribute(attributes, "y"), None);
    }

    #[test]
    fn skipping_and_files_cut_short() {
        let mut events = Events::new("<a><dos><i>1</i></dos><b>2</b><c");
        assert_eq!(events.next(), Some(Event::Start { name: "a", attributes: "" }));
        assert_eq!(events.next(), Some(Event::Start { name: "dos", attributes: "" }));
        events.pass("dos");
        assert_eq!(events.next(), Some(Event::Start { name: "b", attributes: "" }));
        assert_eq!(events.text(), "2");
        assert_eq!(events.next(), Some(Event::End("b")));
        assert_eq!(events.next(), None);
    }
}
