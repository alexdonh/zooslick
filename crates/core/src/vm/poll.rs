//! Polls. The server only passes the steps on, so each client counts the votes itself, by the
//! same rules as the web app.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use zooslack_api::{Message, Submessage};

use super::name_of;
use crate::{Core, Error, Result, store::Store};

/// The server refuses higher ones.
const MAX_INDEX: u32 = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Poll {
    /// Can be empty.
    pub question: String,
    pub options: Vec<PollOption>,
    /// Only the author can change the question.
    pub is_ours: bool,
    /// For the next option that we add.
    pub next_index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PollOption {
    pub key: String,
    pub text: String,
    /// The names of those who chose it.
    pub voters: Vec<String>,
    pub mine: bool,
}

#[derive(Deserialize)]
struct Widget {
    widget_type: String,
    #[serde(default)]
    extra_data: Option<Start>,
}

#[derive(Default, Deserialize)]
struct Start {
    #[serde(default)]
    question: String,
    #[serde(default)]
    options: Vec<String>,
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Step {
    Vote { key: String, vote: i8 },
    NewOption { idx: u32, option: String },
    Question { question: String },
}

/// `None` if the message is no poll.
pub(super) fn poll(message: &Message, store: &Store) -> Option<Poll> {
    struct Choice {
        key: String,
        text: String,
        voters: BTreeSet<u64>,
    }
    fn add(choices: &mut Vec<Choice>, key: String, text: String) {
        // someone else can have had the same idea at the same time
        if !choices.iter().any(|choice| choice.text == text) {
            let voters = BTreeSet::new();
            choices.push(Choice { key, text, voters });
        }
    }

    let (first, steps) = message.submessages.split_first()?;
    let widget: Widget = serde_json::from_str(&first.content).ok()?;
    if widget.widget_type != "poll" {
        return None;
    }
    let start = widget.extra_data.unwrap_or_default();
    let (mut question, mut choices, mut next_index) = (start.question, vec![], 1);
    for (index, text) in start.options.into_iter().enumerate() {
        add(&mut choices, format!("canned,{index}"), text);
    }
    for Submessage {
        sender_id, content, ..
    } in steps
    {
        // steps that we do not know change nothing
        match serde_json::from_str(content) {
            Ok(Step::Vote { key, vote }) => {
                let choice = choices.iter_mut().find(|choice| choice.key == key);
                match (choice, vote) {
                    (Some(choice), 1) => _ = choice.voters.insert(*sender_id),
                    (Some(choice), -1) => _ = choice.voters.remove(sender_id),
                    _ => {}
                }
            }
            Ok(Step::NewOption { idx, option }) if idx <= MAX_INDEX => {
                add(&mut choices, format!("{sender_id},{idx}"), option);
                if *sender_id == store.user_id {
                    next_index = next_index.max(idx + 1);
                }
            }
            Ok(Step::Question { question: new }) if *sender_id == message.sender_id => {
                question = new;
            }
            _ => {}
        }
    }
    let options = choices.into_iter().map(|choice| PollOption {
        mine: choice.voters.contains(&store.user_id),
        voters: choice.voters.iter().map(|id| name_of(store, *id)).collect(),
        key: choice.key,
        text: choice.text,
    });
    Some(Poll {
        question,
        options: options.collect(),
        is_ours: message.sender_id == store.user_id,
        next_index,
    })
}

impl Poll {
    /// Whether this can be a new option.
    pub fn accepts(&self, option: &str) -> bool {
        let option = option.trim();
        !option.is_empty() && !self.options.iter().any(|known| known.text == option)
    }
}

impl Core {
    /// Chooses an option, or takes that back.
    pub async fn vote(&self, account_id: i64, message_id: u64, option: PollOption) -> Result<()> {
        let vote = if option.mine { -1 } else { 1 };
        let key = option.key;
        self.poll_step(account_id, message_id, Step::Vote { key, vote })
            .await
    }

    pub async fn add_poll_option(
        &self,
        account_id: i64,
        message_id: u64,
        poll: &Poll,
        option: &str,
    ) -> Result<()> {
        if !poll.accepts(option) {
            return Err(Error::PollOptionTaken);
        }
        let step = Step::NewOption {
            idx: poll.next_index,
            option: option.trim().into(),
        };
        self.poll_step(account_id, message_id, step).await
    }

    pub async fn change_poll_question(
        &self,
        account_id: i64,
        message_id: u64,
        question: &str,
    ) -> Result<()> {
        let question = question.trim().into();
        self.poll_step(account_id, message_id, Step::Question { question })
            .await
    }

    async fn poll_step(&self, account_id: i64, message_id: u64, step: Step) -> Result<()> {
        let client = self.client(account_id)?;
        let step = serde_json::to_string(&step).expect("plain data");
        self.run(async move { Ok(client.add_submessage(message_id, &step).await?) })
            .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::store::tests::snapshot;

    const ALICE: u64 = 8;
    const BOB: u64 = 9;

    fn message(steps: &[(u64, Value)]) -> Message {
        let steps = steps.iter().zip(1..).map(|((sender, step), id)| {
            json!({"id": id, "message_id": 1, "sender_id": sender, "msg_type": "widget",
                "content": step.to_string()})
        });
        serde_json::from_value(json!({
            "id": 1, "type": "stream", "sender_id": BOB, "sender_full_name": "Bob",
            "avatar_url": null, "content": "<p>/poll</p>", "timestamp": 1, "subject": "",
            "stream_id": 1, "display_recipient": "a", "reactions": [],
            "submessages": steps.collect::<Vec<_>>(),
        }))
        .unwrap()
    }

    fn start(options: &[&str]) -> (u64, Value) {
        let data = json!({"question": "Lunch?", "options": options});
        (BOB, json!({"widget_type": "poll", "extra_data": data}))
    }

    #[test]
    fn counts_like_the_web_app() {
        let store = Store::new(snapshot());
        let vote = |key: &str, vote| json!({"type": "vote", "key": key, "vote": vote});
        let option =
            |idx, option: &str| json!({"type": "new_option", "idx": idx, "option": option});
        let question = |text: &str| json!({"type": "question", "question": text});
        let steps = [
            start(&["Pho", "Pizza", "Pho"]),
            (ALICE, vote("canned,0", 1)),
            (ALICE, vote("canned,0", 1)),
            (BOB, vote("canned,0", 1)),
            (BOB, vote("canned,1", 1)),
            (BOB, vote("canned,1", -1)),
            (BOB, vote("canned,7", 1)),
            (BOB, vote("canned,1", 5)),
            (ALICE, option(4, "Rice")),
            (BOB, option(1, "Rice")),
            (BOB, option(1001, "Too much")),
            (BOB, vote("8,4", 1)),
            (ALICE, question("Mine?")),
            (BOB, question("Dinner?")),
            (BOB, json!({"type": "from the future"})),
        ];
        let poll = poll(&message(&steps), &store).unwrap();
        assert_eq!(poll.question, "Dinner?");
        let options = poll.options.iter();
        let options: Vec<_> = options
            .map(|o| (&*o.key, &*o.text, o.voters.join(" "), o.mine))
            .collect();
        assert_eq!(
            options,
            [
                ("canned,0", "Pho", "Alice Bob".into(), true),
                ("canned,1", "Pizza", String::new(), false),
                ("8,4", "Rice", "Bob".into(), false),
            ]
        );
        assert_eq!((poll.next_index, poll.is_ours), (5, false));
        assert!(poll.accepts("Soup") && !poll.accepts(" Rice ") && !poll.accepts(" "));
    }

    #[test]
    fn other_messages_are_no_polls() {
        let store = Store::new(snapshot());
        let todo = (BOB, json!({"widget_type": "todo", "extra_data": {}}));
        assert_eq!(poll(&message(&[]), &store), None);
        assert_eq!(poll(&message(&[todo]), &store), None);
        // as `/poll` alone makes it
        let bare = (BOB, json!({"widget_type": "poll", "extra_data": null}));
        assert!(poll(&message(&[bare]), &store).unwrap().options.is_empty());
    }
}
