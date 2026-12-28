// A choice is data for one model turn. It never authorizes a command.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Mutex,
    time::Duration,
};
use tokio::sync::oneshot;

pub fn tool() -> Value {
    json!({"type":"function","name":"ask_user","strict":true,
        "description":"Only when a material decision is missing and cannot be discovered from the workspace, ask one short question with 2-4 distinct choices. Never request secrets or execution permissions. Use a separate turn. Do not ask for routine implementation decisions.",
        "parameters":{"type":"object","additionalProperties":false,"required":["question","choices"],
            "properties":{"question":{"type":"string"},"choices":{"type":"array","items":{"type":"string"},"minItems":2,"maxItems":4}}}})
}

#[derive(Default)]
pub struct Queue(Mutex<BTreeMap<String, (Value, oneshot::Sender<usize>)>>);

impl Queue {
    pub fn current(&self) -> Option<Value> {
        self.0
            .lock()
            .unwrap()
            .values()
            .next()
            .map(|(data, _)| data.clone())
    }

    pub fn answer(&self, input: &Value) -> Result<()> {
        let id = input["question"].as_str().context("Missing question ID")?;
        let index = input["choice"].as_u64().context("Missing choice")?;
        let mut queue = self.0.lock().unwrap();
        let (data, _) = queue.get(id).context("Question no longer active")?;
        ensure!(
            index < data["choices"].as_array().unwrap().len() as u64,
            "Invalid choice"
        );
        let (_, tx) = queue.remove(id).unwrap();
        tx.send(index as usize)
            .map_err(|_| anyhow::anyhow!("Question expired"))
    }

    pub async fn ask(&self, args: &Value, worker: Option<usize>) -> Result<String> {
        let valid = |s: &str, n| {
            !s.trim().is_empty() && s.chars().count() <= n && !s.chars().any(char::is_control)
        };
        ensure!(
            args.as_object().is_some_and(|v| v.len() == 2),
            "Only question and choices are allowed"
        );
        let question = args["question"].as_str().context("Missing question")?;
        let choices: Vec<String> = serde_json::from_value(args["choices"].clone())?;
        let mut seen = HashSet::new();
        ensure!(
            valid(question, 240)
                && (2..=4).contains(&choices.len())
                && choices
                    .iter()
                    .all(|s| valid(s, 100) && seen.insert(s.trim().to_lowercase())),
            "Invalid question or choices"
        );
        crate::privacy::check_command(args)?;
        let id = format!("{:032x}", rand::random::<u128>());
        let data = json!({"id":id,"question":question,"worker":worker,"choices":choices});
        let (tx, rx) = oneshot::channel();
        crate::journal::record("question", data.clone())?;
        self.0.lock().unwrap().insert(id.clone(), (data, tx));
        struct Pending<'a>(&'a Queue, String);
        impl Drop for Pending<'_> {
            fn drop(&mut self) {
                self.0.0.lock().unwrap().remove(&self.1);
            }
        }
        let _pending = Pending(self, id.clone());
        crate::activity::show("Waiting for your choice");
        let choice = tokio::time::timeout(Duration::from_secs(900), rx)
            .await
            .context("Question expired. Task paused.")??;
        crate::journal::record(
            "choice",
            json!({"id":id,"choice":choice,"selected":choices[choice]}),
        )?;
        Ok(json!({"selected":choices[choice],"permission_granted":false}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn choices_are_bound_to_question_and_session() -> Result<()> {
        let q = Queue::default();
        let other = Queue::default();
        let args = json!({"question":"Which output?","choices":["CSV","JSON"]});
        let decide = async {
            let v = q.current().unwrap();
            assert_eq!(v["worker"], 2);
            assert_eq!(q.current().unwrap(), v);
            let answer = json!({"question":v["id"],"choice":1});
            assert!(other.answer(&answer).is_err());
            assert!(q.answer(&json!({"question":v["id"],"choice":2})).is_err());
            q.answer(&answer).unwrap();
            assert!(q.answer(&answer).is_err());
        };
        let (answer, ()) = tokio::join!(biased;q.ask(&args,Some(2)),decide);
        assert_eq!(serde_json::from_str::<Value>(&answer?)?["selected"], "JSON");
        assert!(q.current().is_none());
        assert!(
            q.ask(&json!({"question":"choose","choices":["X","x"]}), None)
                .await
                .is_err()
        );
        assert!(
            q.ask(
                &json!({"question":"choose","choices":["X","Y"],"command":"echo"}),
                None
            )
            .await
            .is_err()
        );
        let mut ask = Box::pin(q.ask(&args, None));
        assert!(
            std::future::poll_fn(|cx| std::task::Poll::Ready(ask.as_mut().poll(cx).is_pending()))
                .await
        );
        drop(ask);
        assert!(q.current().is_none());
        Ok(())
    }
}
