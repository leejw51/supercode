// Standard USD per million tokens, input / cached input / output.
// https://developers.openai.com/api/docs/models/gpt-5.4-mini (and sibling model pages)
use anyhow::Result;
use serde_json::Value;

fn rates(name: &str, input: u64) -> Option<(f64, f64, f64)> {
    let model = name
        .get(..name.len().saturating_sub(11))
        .filter(|base| {
            let suffix = &name[base.len()..];
            suffix.len() == 11
                && suffix.bytes().enumerate().all(|(i, b)| {
                    if matches!(i, 0 | 5 | 8) {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                })
        })
        .unwrap_or(name);
    let (i, c, o) = match model {
        "gpt-5.4-mini" => (0.75, 0.075, 4.50),
        "gpt-5.4-nano" => (0.20, 0.02, 1.25),
        "gpt-5.4" => (2.50, 0.25, 15.0),
        "gpt-5.5" => (5., 0.50, 30.),
        "gpt-5.2" | "gpt-5.3-codex" => (1.75, 0.175, 14.),
        "gpt-5-mini" => (0.25, 0.025, 2.),
        "gpt-5" | "gpt-5.1" => (1.25, 0.125, 10.),
        _ => return None,
    };
    Some(
        if matches!(model, "gpt-5.4" | "gpt-5.5") && input > 272000 {
            (i * 2., c * 2., o * 1.5)
        } else {
            (i, c, o)
        },
    )
}

// ECB reference rates per EUR, 2026-12-23. Override locally without a network request.
fn setting(name: &str) -> Option<f64> {
    std::env::var(name)
        .ok()?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.)
}
fn currencies(usd: f64) -> String {
    let krw = usd * setting("SUPERCODE_KRW_PER_USD").unwrap_or(1429.46 / 1.0678);
    let hkd = usd * setting("SUPERCODE_HKD_PER_USD").unwrap_or(8.3685 / 1.0678);
    format!("USD {usd:.6} · KRW {krw:.2} · HKD {hkd:.5}")
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Totals {
    calls: u64,
    tokens: u64,
    #[serde(default)]
    input: Option<u64>,
    #[serde(default)]
    output: Option<u64>,
    usd: f64,
    partial_tokens: bool,
    partial_cost: bool,
    last: Option<Counts>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Counts {
    input: Option<u64>,
    output: Option<u64>,
    cached: u64,
    total: Option<u64>,
    usd: Option<f64>,
    remaining: Option<u64>,
}

impl Counts {
    fn read(response: &Value, model: Option<&str>, remaining: Option<u64>) -> Self {
        let usage = response.get("usage").unwrap_or(&response["usageMetadata"]);
        let count = |names: &[&str]| names.iter().find_map(|key| usage[*key].as_u64());
        let input = count(&["input_tokens", "prompt_tokens", "promptTokenCount"]);
        let output = count(&["output_tokens", "completion_tokens", "candidatesTokenCount"]);
        let total = count(&["total_tokens", "totalTokenCount"])
            .or_else(|| input.zip(output).map(|(i, o)| i.saturating_add(o)));
        let cached = usage["input_tokens_details"]["cached_tokens"]
            .as_u64()
            .or_else(|| usage["prompt_tokens_details"]["cached_tokens"].as_u64())
            .unwrap_or(0)
            .min(input.unwrap_or(0));
        let usd = if model == Some("local:ollama") {
            Some(0.)
        } else {
            input.zip(output).and_then(|(i, o)| {
                if !matches!(
                    response["service_tier"].as_str(),
                    None | Some("default" | "auto" | "standard")
                ) {
                    return None;
                }
                let (a, b, c) = rates(response["model"].as_str().unwrap_or(model?), i)?;
                Some(((i - cached) as f64 * a + cached as f64 * b + o as f64 * c) / 1_000_000.)
            })
        };
        Self {
            input,
            output,
            cached,
            total,
            usd,
            remaining,
        }
    }
}

impl Totals {
    pub fn record(&mut self, c: Counts) -> String {
        if self.calls == 0 {
            self.input = Some(0);
            self.output = Some(0);
        }
        self.input = self
            .input
            .zip(c.input)
            .map(|(sum, n)| sum.saturating_add(n));
        self.output = self
            .output
            .zip(c.output)
            .map(|(sum, n)| sum.saturating_add(n));
        self.calls += 1;
        self.last = Some(c);
        self.tokens = self.tokens.saturating_add(c.total.unwrap_or_default());
        self.usd += c.usd.unwrap_or_default();
        self.partial_tokens |= c.total.is_none();
        self.partial_cost |= c.usd.is_none();
        let number = |v: Option<u64>| v.map_or_else(|| "—".into(), |n| n.to_string());
        let mut line = format!(
            "🪙 API #{} · {} in · {} out · {} tokens · {} {}",
            self.calls,
            number(c.input),
            number(c.output),
            number(c.total),
            if self.partial_tokens {
                "reported"
            } else {
                "task"
            },
            self.tokens
        );
        if c.cached > 0 {
            line.push_str(&format!(" · {} cached", c.cached));
        }
        if let Some(left) = c.remaining {
            line.push_str(&format!(" · rate limit left {left}"));
        }
        if let Some(cost) = c.usd {
            line.push_str(&format!("\n   💵 Est. call  {}", currencies(cost)));
        } else {
            line.push_str("\n   💵 Cost unavailable");
        }
        if !self.partial_cost || self.usd > 0. {
            line.push_str(&format!(
                "\n   📊 Est. {}  {}",
                if self.partial_cost { "known" } else { "task" },
                currencies(self.usd)
            ));
            if !self.partial_cost
                && let Some(budget) = setting("SUPERCODE_MAX_TASK_USD")
                    .or_else(|| setting("SUPERCODE_TASK_BUDGET_USD"))
            {
                line.push_str(&format!(
                    " · budget left USD {:.4}",
                    (budget - self.usd).max(0.)
                ));
            }
        }
        line
    }
}

// Journal rows contain cumulative snapshots. Adding them would count earlier calls twice.
pub fn dashboard(db: &rusqlite::Connection, session: i64, base: &str) -> Result<Value> {
    use rusqlite::OptionalExtension;
    let raw:Option<String> = db.query_row(
        "SELECT detail FROM agent_progress WHERE session=?1 AND cwd=?2 AND kind='usage'
         AND goal=(SELECT goal FROM agent_progress WHERE session=?1 AND cwd=?2 ORDER BY id DESC LIMIT 1)
         ORDER BY id DESC LIMIT 1", rusqlite::params![session,base], |row|row.get(0)).optional()?;
    let Some(raw) = raw else {
        return Ok(Value::Null);
    };
    let t: Totals = serde_json::from_str(&raw)?;
    Ok(serde_json::json!({
        "calls":t.calls, "tokens":t.tokens, "input":t.input, "output":t.output,
        "partial":t.partial_tokens, "partialCost":t.partial_cost,
        "cost":(!t.partial_cost || t.usd>0.).then(||currencies(t.usd))
    }))
}

pub fn report(response: &Value, model: Option<&str>, remaining: Option<u64>) -> Result<()> {
    let line = crate::journal::usage(Counts::read(response, model, remaining))?;
    if crate::activity::CURRENT
        .try_with(|run| run.report_usage(&line))
        .is_err()
    {
        crate::terminal::log(line);
    }
    Ok(())
}

#[test]
fn counts_and_cost() {
    use serde_json::json;
    let data = json!({"model":"gpt-5.4-mini-2026-03-17","usage":{"input_tokens":16000,"output_tokens":1000,"total_tokens":17000,"input_tokens_details":{"cached_tokens":10000}}});
    let c = Counts::read(&data, Some("gpt-5.4-mini"), Some(80000));
    assert!((c.usd.unwrap() - 0.00975).abs() < 1e-10);
    let mut t = Totals::default();
    let line = t.record(c);
    for part in [
        "USD 0.009750",
        "KRW",
        "HKD",
        "rate limit left 80000",
        "task 17000",
    ] {
        assert!(line.contains(part));
    }
    let next = Counts::read(
        &json!({"usage":{"prompt_tokens":4,"completion_tokens":3}}),
        None,
        None,
    );
    assert!(t.record(next).contains("task 17007"));
    assert!(
        t.record(Counts::read(&json!({}), None, None))
            .contains("reported 17007")
    );
    assert_eq!(rates("gpt-5.4", 272001), Some((5., 0.5, 22.5)));
    assert_eq!(rates("gpt-5.4-unknown", 1), None);
}

impl Totals {
    pub(crate) fn check_tokens(&self, limit: u64) -> Result<()> {
        anyhow::ensure!(
            !self.partial_tokens && self.tokens < limit,
            "Task token threshold reached or usage unknown. Progress saved."
        );
        Ok(())
    }
    pub(crate) fn check_budget(&self, limit: f64, model: Option<&str>) -> Result<()> {
        anyhow::ensure!(
            limit.is_finite() && limit >= 0.,
            "Invalid SUPERCODE_MAX_TASK_USD"
        );
        if model == Some("local:ollama") {
            return Ok(());
        }
        anyhow::ensure!(
            !self.partial_cost && model.and_then(|m| rates(m, 0)).is_some(),
            "No reliable model price for the USD limit. Progress saved."
        );
        anyhow::ensure!(
            self.usd < limit,
            "Estimated task cost reached the USD limit. Progress saved."
        );
        Ok(())
    }
}
