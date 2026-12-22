use std::collections::BTreeMap;

/// Something a screen can show.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Flag(bool),
    List(Vec<View>),
}

/// What there is to show, by name. It says nothing about looks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View(BTreeMap<&'static str, Value>);

impl View {
    pub fn text(mut self, name: &'static str, value: impl ToString) -> View {
        self.0.insert(name, Value::Text(value.to_string()));
        self
    }

    pub fn flag(mut self, name: &'static str, value: bool) -> View {
        self.0.insert(name, Value::Flag(value));
        self
    }

    pub fn list(mut self, name: &'static str, items: impl IntoIterator<Item = View>) -> View {
        self.0.insert(name, Value::List(items.into_iter().collect()));
        self
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    /// Everything in `other` too.
    pub fn with(mut self, other: View) -> View {
        self.0.extend(other.0);
        self
    }
}

/// A view and those around it: a card can show what is on the card or anything on the screen.
#[derive(Clone, Copy)]
pub(crate) struct Scope<'a> {
    pub view: &'a View,
    pub around: Option<&'a Scope<'a>>,
}

impl<'a> Scope<'a> {
    pub fn get(&self, name: &str) -> Option<&'a Value> {
        match self.view.get(name) {
            Some(v) => Some(v),
            None => self.around.and_then(|s| s.get(name)),
        }
    }

    /// Whether `name` is on: a raised flag, or text or a list with anything in it. `!name` turns it round.
    pub fn is(&self, name: &str) -> bool {
        if let Some(name) = name.strip_prefix('!') {
            return !self.is(name);
        }
        match self.get(name) {
            Some(Value::Flag(on)) => *on,
            Some(Value::Text(t)) => !t.is_empty(),
            Some(Value::List(l)) => !l.is_empty(),
            None => false,
        }
    }

    /// Everything it can see, as one view.
    pub fn all(&self) -> View {
        self.around.map(|s| s.all()).unwrap_or_default().with(self.view.clone())
    }

    /// `template` with each `{name}` replaced by its text.
    pub fn fill(&self, template: &str) -> String {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some((before, after)) = rest.split_once('{') {
            out.push_str(before);
            let Some((name, after)) = after.split_once('}') else { break };
            if let Some(Value::Text(t)) = self.get(name) {
                out.push_str(t);
            }
            rest = after;
        }
        out.push_str(rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_sees_its_own_values_first_and_then_the_screens() {
        let screen = View::default().text("name", "Factory").text("fuel", 340).flag("busy", false);
        let card = View::default().text("name", "Tank").list("queue", []);
        let outer = Scope { view: &screen, around: None };
        let s = Scope { view: &card, around: Some(&outer) };
        assert_eq!(s.fill("{name}: {fuel} fuel{nothing}"), "Tank: 340 fuel");
        assert!(s.is("name") && !s.is("busy") && s.is("!busy") && !s.is("queue") && !s.is("nothing"));
    }
}
