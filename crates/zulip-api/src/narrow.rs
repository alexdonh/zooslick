use serde::Serialize;

/// A filter for messages; all terms must match. `Narrow::default()` matches everything.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Narrow(Vec<Term>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Term {
    operator: &'static str,
    operand: Operand,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    negated: bool,
}

/// The server wants ids as numbers, not as text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Operand {
    Id(u64),
    Ids(Vec<u64>),
    Text(String),
}

impl From<u64> for Operand {
    fn from(id: u64) -> Self {
        Self::Id(id)
    }
}

impl From<&[u64]> for Operand {
    fn from(ids: &[u64]) -> Self {
        Self::Ids(ids.to_vec())
    }
}

impl From<&str> for Operand {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

impl Narrow {
    /// For operators without their own method, such as `is`, `has`, `sender` and `search`.
    pub fn term(mut self, operator: &'static str, operand: impl Into<Operand>) -> Self {
        self.0.push(Term {
            operator,
            operand: operand.into(),
            negated: false,
        });
        self
    }

    /// Like [`Narrow::term`], but matches messages that do not fit the term.
    pub fn not(mut self, operator: &'static str, operand: impl Into<Operand>) -> Self {
        self = self.term(operator, operand);
        self.0.last_mut().expect("just added").negated = true;
        self
    }

    pub fn channel(self, stream_id: u64) -> Self {
        self.term("channel", stream_id)
    }

    /// An empty topic means the channel's main messages.
    pub fn topic(self, topic: &str) -> Self {
        self.term("topic", topic)
    }

    /// The conversation with these users. Our own id is only needed for messages to self.
    pub fn dm(self, user_ids: &[u64]) -> Self {
        self.term("dm", user_ids)
    }

    /// The conversation that holds this message now, even after it was moved or renamed.
    pub fn with(self, message_id: u64) -> Self {
        self.term("with", message_id)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, to_value};

    use super::*;

    /// The examples in Zulip's `api_docs/construct-narrow.md`.
    #[test]
    fn documented_examples() {
        let narrow = Narrow::default()
            .term("channel", "announce")
            .not("sender", "iago@zulip.com")
            .term("search", "cool sunglasses");
        let expected = json!([
            {"operator": "channel", "operand": "announce"},
            {"operator": "sender", "operand": "iago@zulip.com", "negated": true},
            {"operator": "search", "operand": "cool sunglasses"},
        ]);
        assert_eq!(to_value(narrow).unwrap(), expected);

        let narrow = Narrow::default().dm(&[1234, 5678]).term("sender", 1234);
        let expected = json!([
            {"operator": "dm", "operand": [1234, 5678]},
            {"operator": "sender", "operand": 1234},
        ]);
        assert_eq!(to_value(narrow).unwrap(), expected);
    }

    #[test]
    fn empty_topic_and_with() {
        let narrow = Narrow::default().channel(3).topic("").with(12345);
        let expected = json!([
            {"operator": "channel", "operand": 3},
            {"operator": "topic", "operand": ""},
            {"operator": "with", "operand": 12345},
        ]);
        assert_eq!(to_value(narrow).unwrap(), expected);
        assert_eq!(to_value(Narrow::default()).unwrap(), json!([]));
    }
}
