//! To-do lists (`/todo` widget). The server only broadcasts submessages, so each client builds
//! task state itself using the same rules as the Zulip web app (`web/src/todo_data.ts`).

use serde::{Deserialize, Serialize};
use zooslack_api::{Message, Submessage};

use crate::{Core, Error, Result, store::Store};

/// Maximum task index accepted by Zulip's web client.
const MAX_INDEX: u32 = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TodoList {
    /// Defaults to `"Task list"` when the author leaves it empty.
    pub title: String,
    pub tasks: Vec<TodoTask>,
    /// Only the author can rename the list.
    pub is_ours: bool,
    /// Next task index for the current user.
    pub next_index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TodoTask {
    /// Key used in `strike` submessages (`"{idx},canned"` or `"{idx},{sender_id}"`).
    pub key: String,
    pub task: String,
    pub desc: String,
    pub completed: bool,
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
    task_list_title: String,
    #[serde(default)]
    tasks: Vec<StartTask>,
}

#[derive(Deserialize)]
struct StartTask {
    task: String,
    #[serde(default)]
    desc: String,
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Step {
    NewTaskListTitle {
        title: String,
    },
    NewTask {
        key: u32,
        task: String,
        #[serde(default)]
        desc: String,
        #[serde(default)]
        completed: bool,
    },
    Strike {
        key: String,
    },
}

/// `None` if the message is not a to-do list widget.
pub(super) fn todo(message: &Message, store: &Store) -> Option<TodoList> {
    fn add(tasks: &mut Vec<TodoTask>, key: String, task: String, desc: String, completed: bool) {
        if !tasks.iter().any(|existing| existing.task == task) {
            tasks.push(TodoTask {
                key,
                task,
                desc,
                completed,
            });
        }
    }

    let (first, steps) = message.submessages.split_first()?;
    let widget: Widget = serde_json::from_str(&first.content).ok()?;
    if widget.widget_type != "todo" {
        return None;
    }
    let start = widget.extra_data.unwrap_or_default();
    let mut title = if start.task_list_title.is_empty() {
        "Task list".to_owned()
    } else {
        start.task_list_title
    };
    let mut tasks = vec![];
    let mut next_index = 1;
    for (index, item) in start.tasks.into_iter().enumerate() {
        add(
            &mut tasks,
            format!("{index},canned"),
            item.task,
            item.desc,
            false,
        );
    }
    for Submessage {
        sender_id, content, ..
    } in steps
    {
        match serde_json::from_str(content) {
            Ok(Step::NewTaskListTitle { title: new_title }) if *sender_id == message.sender_id => {
                title = new_title;
            }
            Ok(Step::NewTask {
                key,
                task,
                desc,
                completed,
            }) if key <= MAX_INDEX => {
                add(
                    &mut tasks,
                    format!("{key},{sender_id}"),
                    task,
                    desc,
                    completed,
                );
                if *sender_id == store.user_id && next_index <= key {
                    next_index = key + 1;
                }
            }
            Ok(Step::Strike { key }) => {
                if let Some(item) = tasks.iter_mut().find(|item| item.key == key) {
                    item.completed = !item.completed;
                }
            }
            _ => {}
        }
    }
    Some(TodoList {
        title,
        tasks,
        is_ours: message.sender_id == store.user_id,
        next_index,
    })
}

impl TodoList {
    /// Whether `task` can be added (non-empty and not a duplicate).
    pub fn accepts(&self, task: &str) -> bool {
        let task = task.trim();
        !task.is_empty() && !self.tasks.iter().any(|existing| existing.task == task)
    }
}

impl Core {
    /// Toggles the completed state of a to-do task (`strike` submessage).
    pub async fn toggle_todo(
        &self,
        account_id: i64,
        message_id: u64,
        task_key: String,
    ) -> Result<()> {
        self.todo_step(account_id, message_id, Step::Strike { key: task_key })
            .await
    }

    /// Adds a new task to a to-do list widget (`new_task` submessage).
    pub async fn add_todo_task(
        &self,
        account_id: i64,
        message_id: u64,
        todo: &TodoList,
        task: &str,
        desc: &str,
    ) -> Result<()> {
        if !todo.accepts(task) {
            return Err(Error::TodoTaskTaken);
        }
        let step = Step::NewTask {
            key: todo.next_index,
            task: task.trim().into(),
            desc: desc.trim().into(),
            completed: false,
        };
        self.todo_step(account_id, message_id, step).await
    }

    /// Renames a to-do list (author only).
    pub async fn change_todo_title(
        &self,
        account_id: i64,
        message_id: u64,
        title: &str,
    ) -> Result<()> {
        let title = title.trim().into();
        self.todo_step(account_id, message_id, Step::NewTaskListTitle { title })
            .await
    }

    async fn todo_step(&self, account_id: i64, message_id: u64, step: Step) -> Result<()> {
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
            "avatar_url": null, "content": "<p>/todo</p>", "timestamp": 1, "subject": "",
            "stream_id": 1, "display_recipient": "a", "reactions": [],
            "submessages": steps.collect::<Vec<_>>(),
        }))
        .unwrap()
    }

    #[test]
    fn replays_todo_submessages_like_web_app() {
        let store = Store::new(snapshot());
        let start = (
            BOB,
            json!({
                "widget_type": "todo",
                "extra_data": {
                    "task_list_title": "Release",
                    "tasks": [
                        {"task": "Build", "desc": "macOS"},
                        {"task": "Tag", "desc": ""},
                        {"task": "Build", "desc": "dup"}
                    ]
                }
            }),
        );
        let steps = [
            start,
            (ALICE, json!({"type": "strike", "key": "0,canned"})),
            (BOB, json!({"type": "strike", "key": "1,canned"})),
            (ALICE, json!({"type": "strike", "key": "1,canned"})),
            (
                ALICE,
                json!({"type": "new_task", "key": 3, "task": "Announce", "desc": "Blog", "completed": false}),
            ),
            (BOB, json!({"type": "strike", "key": "3,8"})),
            (
                ALICE,
                json!({"type": "new_task_list_title", "title": "Nope"}),
            ),
            (BOB, json!({"type": "new_task_list_title", "title": "Ship"})),
        ];
        let list = todo(&message(&steps), &store).unwrap();
        assert_eq!(list.title, "Ship");
        assert!(!list.is_ours);
        assert_eq!(list.next_index, 4);
        assert_eq!(
            list.tasks
                .iter()
                .map(|t| (&*t.key, &*t.task, &*t.desc, t.completed))
                .collect::<Vec<_>>(),
            [
                ("0,canned", "Build", "macOS", true),
                ("1,canned", "Tag", "", false),
                ("3,8", "Announce", "Blog", true),
            ]
        );
        assert!(list.accepts("Monitor") && !list.accepts("Tag") && !list.accepts(" "));
    }

    #[test]
    fn non_todo_messages_return_none() {
        let store = Store::new(snapshot());
        let poll = (BOB, json!({"widget_type": "poll", "extra_data": {}}));
        assert_eq!(todo(&message(&[]), &store), None);
        assert_eq!(todo(&message(&[poll]), &store), None);
        let empty = (BOB, json!({"widget_type": "todo", "extra_data": null}));
        let list = todo(&message(&[empty]), &store).unwrap();
        assert_eq!(list.title, "Task list");
        assert!(list.tasks.is_empty());
    }
}
