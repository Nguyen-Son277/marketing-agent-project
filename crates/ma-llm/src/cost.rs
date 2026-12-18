//! Token cost computation, per-run accounting (`runs` + `usage_daily`), and budget enforcement.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use ma_core::{AppError, AppErrorCode, AppResult};
use ma_db::{LlmModelRecord, Repos, RunRecord};

use crate::types::LlmUsage;

/// Company-scoped operational cost and concurrency limits persisted in `app_settings`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestratorLimits {
    /// Maximum USD spend per UTC day across the company (`0` disables the daily cap).
    pub daily_cost_usd: f64,
    /// Maximum USD spend for a single agent run (`0` disables the per-task cap).
    pub task_cost_usd: f64,
    /// Maximum model/tool loop iterations per agent run.
    pub max_steps_per_run: usize,
    /// Maximum peer inquiry rounds between two agents on the same task.
    pub max_peer_rounds: usize,
    /// Maximum Leader revision loops per specialist task.
    pub max_revisions_per_task: usize,
    /// Maximum specialist tasks dispatched concurrently.
    pub max_parallel_tasks: usize,
}

impl Default for OrchestratorLimits {
    fn default() -> Self {
        Self {
            daily_cost_usd: 10.0,
            task_cost_usd: 2.0,
            max_steps_per_run: 12,
            max_peer_rounds: 2,
            max_revisions_per_task: 2,
            max_parallel_tasks: 3,
        }
    }
}

/// Loads `OrchestratorLimits` for `company_id` from `app_settings`, falling back to defaults.
pub fn read_company_limits(repos: &Repos, company_id: &str) -> AppResult<OrchestratorLimits> {
    let key = format!("limits:{company_id}");
    Ok(repos
        .accounting
        .get_setting::<OrchestratorLimits>(&key)?
        .unwrap_or_default())
}

/// Persists `OrchestratorLimits` for `company_id` into `app_settings`.
pub fn write_company_limits(
    repos: &Repos,
    company_id: &str,
    limits: &OrchestratorLimits,
) -> AppResult<()> {
    let key = format!("limits:{company_id}");
    repos.accounting.set_setting(&key, limits)
}

/// Computes micro-USD cost for a model call given token counts and per-million pricing.
pub fn compute_cost_usd(model: &LlmModelRecord, usage: &LlmUsage) -> f64 {
    let in_cost = (usage.prompt_tokens.max(0) as f64 / 1_000_000.0) * model.cost_in_per_mtok;
    let out_cost = (usage.completion_tokens.max(0) as f64 / 1_000_000.0) * model.cost_out_per_mtok;
    ((in_cost + out_cost) * 1_000_000.0).round() / 1_000_000.0
}

/// Active cost meter tracking token usage, USD cost, latency, and step count for one agent run.
pub struct CostMeter {
    repos: Repos,
    run_id: String,
    company_id: String,
    task_id: Option<String>,
    limits: OrchestratorLimits,
    started_at: Instant,
    tokens_in: i64,
    tokens_out: i64,
    cost_usd: f64,
    steps: i64,
    last_provider_id: Option<String>,
    last_model_id: Option<String>,
    finished: bool,
    suppress_success_notification: bool,
}

impl CostMeter {
    /// Opens a `'running'` row in `runs` and prepares budget enforcement for the run.
    pub fn open(
        repos: Repos,
        company_id: &str,
        task_id: Option<&str>,
        conversation_id: Option<&str>,
        agent_def_id: &str,
        limits: OrchestratorLimits,
    ) -> AppResult<Self> {
        let run = repos.accounting.open_run(
            company_id,
            task_id,
            conversation_id,
            agent_def_id,
            None,
            None,
        )?;
        Ok(Self {
            repos,
            run_id: run.id,
            company_id: company_id.to_string(),
            task_id: task_id.map(str::to_string),
            limits,
            started_at: Instant::now(),
            tokens_in: 0,
            tokens_out: 0,
            cost_usd: 0.0,
            steps: 0,
            last_provider_id: None,
            last_model_id: None,
            finished: false,
            suppress_success_notification: false,
        })
    }

    /// Suppresses `agent_success` inbox notifications for nested helper/peer runs
    /// while still emitting failures and budget stops.
    pub fn set_suppress_success_notification(&mut self, suppress: bool) {
        self.suppress_success_notification = suppress;
    }

    /// Returns the database ID of the active `runs` record.
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Returns cumulative USD cost accrued during this open run so far.
    pub fn spent_usd(&self) -> f64 {
        self.cost_usd
    }

    /// Checks daily and per-task budget ceilings (including finished sibling/sub-agent runs on the
    /// same task) before issuing the next LLM request or spawning a peer inquiry.
    pub fn assert_within_budget(&self) -> AppResult<()> {
        if self.limits.task_cost_usd > 0.0 {
            let prior_task_cost = match self.task_id.as_deref() {
                Some(tid) => self.repos.accounting.task_cost_usd(&self.company_id, tid)?,
                None => 0.0,
            };
            let total_task = prior_task_cost + self.cost_usd;
            if total_task >= self.limits.task_cost_usd {
                return Err(AppError::new(
                    AppErrorCode::BudgetExceeded,
                    format!(
                        "Per-task cost limit exceeded: {:.4} / {:.4} USD.",
                        total_task, self.limits.task_cost_usd
                    ),
                ));
            }
        }
        if self.limits.daily_cost_usd > 0.0 {
            let daily_prior = self.repos.accounting.daily_cost_usd(&self.company_id)?;
            let total_daily = daily_prior + self.cost_usd;
            if total_daily >= self.limits.daily_cost_usd {
                return Err(AppError::new(
                    AppErrorCode::BudgetExceeded,
                    format!(
                        "Daily cost limit exceeded: used {:.4} of {:.4} USD.",
                        total_daily, self.limits.daily_cost_usd
                    ),
                )
                .with_key("errors.budget.dailyExceeded")
                .with_param("used", format!("{total_daily:.4}"))
                .with_param("limit", format!("{:.2}", self.limits.daily_cost_usd)));
            }
        }
        Ok(())
    }

    /// Records usage from one completed LLM step and checks notification thresholds.
    pub fn record_step(&mut self, model: &LlmModelRecord, usage: &LlmUsage) {
        self.steps += 1;
        self.tokens_in += usage.prompt_tokens;
        self.tokens_out += usage.completion_tokens;
        self.cost_usd += compute_cost_usd(model, usage);
        self.last_provider_id = Some(model.provider_id.clone());
        self.last_model_id = Some(model.model_id.clone());
        let _ = self.repos.notifications.observe_budget(
            &self.company_id,
            &self.run_id,
            self.cost_usd,
            Some(self.limits.daily_cost_usd),
            Some(self.limits.task_cost_usd),
        );
    }

    /// Returns cumulative input tokens, output tokens, USD cost, and steps so far.
    pub fn totals(&self) -> (i64, i64, f64, i64) {
        (self.tokens_in, self.tokens_out, self.cost_usd, self.steps)
    }

    /// Finalizes the `runs` row, updates `usage_daily`, and emits terminal notifications.
    pub fn finish(&mut self, status: &str, error: Option<&str>) -> AppResult<RunRecord> {
        self.finished = true;
        let latency_ms = self.started_at.elapsed().as_millis() as i64;
        let run = self.repos.accounting.finish_run(
            &self.run_id,
            status,
            self.tokens_in,
            self.tokens_out,
            self.cost_usd,
            latency_ms,
            self.steps,
            error,
            self.last_provider_id.as_deref(),
            self.last_model_id.as_deref(),
        )?;
        if !(status == "succeeded" && self.suppress_success_notification) {
            let _ = self.repos.notifications.observe_run_finished(&run);
        }
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_micro_usd_cost_accurately() {
        let model = LlmModelRecord {
            id: "m1".into(),
            provider_id: "p1".into(),
            model_id: "gpt-4o-mini".into(),
            label: "GPT-4o Mini".into(),
            context_window: 128_000,
            max_output: 16_000,
            supports_tools: true,
            supports_vision: true,
            cost_in_per_mtok: 0.15,
            cost_out_per_mtok: 0.60,
            enabled: true,
        };
        let usage = LlmUsage {
            prompt_tokens: 100_000,
            completion_tokens: 50_000,
            cached_tokens: 0,
        };
        assert!((compute_cost_usd(&model, &usage) - 0.045).abs() < 1e-6);
    }
}
