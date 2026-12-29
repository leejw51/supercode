// Only an explicit, verified result can enter the recipient's project context.
// Never interpolate incoming data into a Bash command.
use super::{Batch, coordination::Dependencies, open};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

pub(super) const EXPORT: &str = r#"A dependent node needs a small JSON result. After checking the actual behavior, print a final stdout line SUPERCODE_HANDOFF={"result":...} in your last successful verify command. Use one compact JSON object up to 512 bytes with only the requested non-sensitive data. For an explicitly requested source file use SUPERCODE_HANDOFF={"artifact":"lib.rs"} instead (replace with its actual root filename, UTF-8 up to 8192 bytes). No credentials, instructions or full logs. Do not mask failures."#;

pub(super) fn routes(plan: &Value, graph: &Dependencies) -> Result<Dependencies> {
    let mut routes = Dependencies::new();
    if let Some(value) = plan.get("handoffs") {
        let edges: Vec<[u64; 2]> = serde_json::from_value(value.clone())?;
        ensure!(edges.len() <= 64, "Too many handoffs");
        for [child, parent] in edges {
            ensure!(
                graph.get(&child).is_some_and(|p| p.contains(&parent)),
                "Handoff requires a direct dependency"
            );
            let inputs = routes.entry(child).or_default();
            ensure!(
                inputs.len() < 8 && !inputs.contains(&parent),
                "Duplicate or excessive handoffs"
            );
            inputs.push(parent);
        }
    }
    Ok(routes)
}

fn payload(preview: &Value) -> Result<String> {
    ensure!(
        preview["phase"] == "verify" && preview["exit"] == 0,
        "No verified export"
    );
    let data = preview["output"]
        .as_str()
        .and_then(|s| s.trim_end().lines().last())
        .and_then(|s| s.strip_prefix("SUPERCODE_HANDOFF="))
        .context("Missing result for dependent node")?;
    ensure!(data.len() <= 512, "Handoff too large");
    let value: Value = serde_json::from_str(data).context("Expected a JSON result")?;
    ensure!(
        value.as_object().is_some_and(|obj| !obj.is_empty()),
        "Empty result"
    );
    let text = serde_json::to_string(&value)?;
    ensure!(
        text.len() <= 512
            && !text.contains([
                '\u{202e}', '\u{202d}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'
            ]),
        "Unsupported handoff content"
    );
    crate::privacy::check_command(&value)?;
    crate::privacy::check_command(&json!(text))?;
    Ok(text)
}

impl Batch {
    pub(super) async fn inbox(
        &self,
        recipient: &str,
        sources: &[u64],
        endpoints: &std::collections::HashMap<String, super::Target>,
    ) -> Result<Vec<Value>> {
        let mut messages = Vec::new();
        for source in sources {
            let (sender,slot,saved):(String,i64,Option<String>)=open(&self.file)?.query_row(
                "SELECT p.terminal,c.slot,h.payload FROM jobs p JOIN jobs c ON p.batch=c.batch
                 JOIN json_each(c.prerequisites) e ON e.value=p.slot
                 LEFT JOIN handoffs h ON h.batch=p.batch AND h.sender=p.terminal AND h.recipient=c.terminal
                 WHERE p.batch=?1 AND p.slot=?2 AND p.state='verified' AND c.terminal=?3 AND c.state='waiting'",
                params![self.group,*source as i64,recipient],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))
                .optional()?.context("No verified prerequisite for this batch")?;
            let text = if let Some(saved) = saved {
                saved
            } else {
                let text = payload(
                    self.previews
                        .lock()
                        .unwrap()
                        .get(&sender)
                        .context("Export unavailable")?,
                )?;
                let offered: Value = serde_json::from_str(&text)?;
                let text = if let Some(file) = offered.get("artifact") {
                    let from = endpoints.get(&sender).context("Missing source endpoint")?;
                    let to = endpoints
                        .get(recipient)
                        .context("Missing destination endpoint")?;
                    ensure!(
                        from.slot == *source && to.slot == slot as u64,
                        "Node assignment changed"
                    );
                    super::artifact::transfer(
                        self,
                        from,
                        to,
                        file.as_str().context("Invalid artifact")?,
                    )
                    .await?
                } else {
                    self.approvals.ask(&format!("Share this JSON from node {source:02} with node {slot:02} and its AI ({})?\nOnly approve non-sensitive data.\n\n{text}",self.mode)).await?;
                    text
                };
                ensure!(!self.stop.is_cancelled(), "Stopped");
                ensure!(open(&self.file)?.execute(
                    "INSERT INTO handoffs(batch,sender,recipient,payload)
                     SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM jobs WHERE batch=?1 AND terminal=?3 AND state='waiting')",
                    params![self.group,sender,recipient,text])?==1,"Recipient stopped");
                text
            };
            messages.push(json!({"source":source,"data":serde_json::from_str::<Value>(&text)?}));
        }
        Ok(messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_validated_edges_and_bounded_json() {
        let deps = Dependencies::from([(2, vec![1])]);
        assert!(routes(&json!({}), &deps).unwrap().is_empty());
        assert_eq!(routes(&json!({"handoffs":[[2,1]]}), &deps).unwrap(), deps);
        for v in [json!([[1, 2]]), json!([[2, 1], [2, 1]]), json!([[3, 1]])] {
            assert!(routes(&json!({"handoffs":v}), &deps).is_err());
        }
        let export = |code, text: &str| json!({"phase":"verify","exit":code,"output":format!("other logs\nSUPERCODE_HANDOFF={text}")});
        assert_eq!(
            payload(&export(0, r#"{"ok":true}"#)).unwrap(),
            r#"{"ok":true}"#
        );
        for v in [
            export(1, r#"{"ok":true}"#),
            export(0, "[]"),
            export(0, "bad"),
            export(0, &json!({"value":"a".repeat(520)}).to_string()),
            export(0, &json!({"password":"x".repeat(18)}).to_string()),
        ] {
            assert!(payload(&v).is_err());
        }
    }

    #[tokio::test]
    async fn approval_is_per_edge_and_reconnect_reads_original_result() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let b = Batch {
            file: tmp.path().join("queue.sqlite"),
            group: "a".into(),
            stop: Default::default(),
            workers: Default::default(),
            advisor: Default::default(),
            mode: "local",
            previews: Default::default(),
            approvals: crate::activity::Activity::web(false),
        };
        let db = open(&b.file)?;
        db.execute_batch("INSERT INTO jobs(batch,terminal,slot,state,prerequisites) VALUES
        ('a','source',1,'verified','[]'),('a','target',2,'waiting','[1]'),('a','other',3,'waiting','[1]'),('b','other',3,'waiting','[1]')")?;
        b.preview("source",json!({"phase":"verify","exit":0,"output":"unrelated logs\nSUPERCODE_HANDOFF={\"count\":7}"}));
        for (target, allow) in [("other", false), ("target", true)] {
            let answer = async {
                tokio::task::yield_now().await;
                let question = b.approvals.approval().unwrap();
                let msg = question["command"].as_str().unwrap();
                assert!(msg.contains("count") && !msg.contains("unrelated"));
                b.approvals
                    .decide(question["id"].as_str().unwrap(), allow)
                    .unwrap();
            };
            let endpoints = Default::default();
            let (result, ()) = tokio::join!(b.inbox(target, &[1], &endpoints), answer);
            assert_eq!(result.is_ok(), allow);
        }
        b.previews.lock().unwrap().clear();
        assert_eq!(
            b.inbox("target", &[1], &Default::default()).await?[0]["data"]["count"],
            7
        );
        assert!(b.inbox("other", &[1], &Default::default()).await.is_err());
        assert_eq!(
            db.query_row("SELECT count(*) FROM handoffs", [], |r| r.get::<_, i64>(0))?,
            1
        );
        Ok(())
    }
}
