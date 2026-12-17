//! Tier-aware model routing, fallback chain resolution, and capability filtering.

use std::collections::HashSet;

use ma_core::{AppError, AppErrorCode, AppResult};
use ma_db::{LlmModelRecord, LlmProviderRecord, Repos, ResolvedAgent};

/// Resolved model + provider candidate ready for adapter dispatch.
#[derive(Debug, Clone)]
pub struct ModelCandidate {
    pub model: LlmModelRecord,
    pub provider: LlmProviderRecord,
    pub reasoning_effort: Option<String>,
    pub max_tokens: Option<i64>,
}

/// Capabilities required by a particular agent turn.
#[derive(Debug, Clone, Copy, Default)]
pub struct RouteRequirements {
    /// True when the request includes tool schemas that the model must be able to invoke.
    pub needs_tools: bool,
    /// True when the request includes images requiring vision support.
    pub needs_vision: bool,
}

/// Resolves an ordered, deduplicated chain of `(model, provider)` candidates for a company agent.
///
/// Escalation order:
/// 1. Explicit `preset.model_fk` (or `model_routes` for `preset.tier`)
/// 2. Explicit `agent_model_fallbacks` ordered by `position`
/// 3. Higher-tier `model_routes` (`light -> standard -> deep`)
///
/// Never invents an unconfigured model: returns HTTP `424 needs_configuration` when none match.
pub fn resolve_model_chain(
    repos: &Repos,
    agent: &ResolvedAgent,
    reqs: RouteRequirements,
) -> AppResult<Vec<ModelCandidate>> {
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut raw_candidates: Vec<ModelCandidate> = Vec::new();

    let push_model_fk = |fk: &str,
                         reasoning: Option<String>,
                         max_tok: Option<i64>,
                         seen: &mut HashSet<String>,
                         out: &mut Vec<ModelCandidate>|
     -> AppResult<()> {
        if !seen.insert(fk.to_string()) {
            return Ok(());
        }
        let Some(model) = repos.llm.find_model(fk)? else {
            return Ok(());
        };
        if !model.enabled {
            return Ok(());
        }
        let Some(provider) = repos.llm.find_provider(&model.provider_id)? else {
            return Ok(());
        };
        if !provider.enabled {
            return Ok(());
        }
        out.push(ModelCandidate {
            model,
            provider,
            reasoning_effort: reasoning,
            max_tokens: max_tok,
        });
        Ok(())
    };

    // 1. Explicit preset model or route matching preset tier.
    if let Some(ref fk) = agent.preset.model_fk {
        push_model_fk(
            fk,
            agent.preset.reasoning_effort.clone(),
            agent.preset.max_tokens,
            &mut seen_ids,
            &mut raw_candidates,
        )?;
    } else if let Some(route) =
        repos
            .llm
            .find_route(&agent.company_id, &agent.agent_def.id, &agent.preset.tier)?
    {
        push_model_fk(
            &route.model_fk,
            route
                .reasoning_effort
                .or_else(|| agent.preset.reasoning_effort.clone()),
            route.max_tokens.or(agent.preset.max_tokens),
            &mut seen_ids,
            &mut raw_candidates,
        )?;
    }

    // 2. Ordered agent fallbacks.
    let fallbacks = repos
        .llm
        .list_agent_fallbacks(&agent.company_id, &agent.agent_def.id)?;
    for fb in fallbacks {
        push_model_fk(
            &fb.model_fk,
            agent.preset.reasoning_effort.clone(),
            agent.preset.max_tokens,
            &mut seen_ids,
            &mut raw_candidates,
        )?;
    }

    // 3. Escalation tiers via model_routes (light -> standard -> deep).
    let escalation_tiers: &[&str] = match agent.preset.tier.as_str() {
        "light" => &["standard", "deep"],
        "standard" => &["deep"],
        _ => &[],
    };
    for tier in escalation_tiers {
        if let Some(route) = repos
            .llm
            .find_route(&agent.company_id, &agent.agent_def.id, tier)?
        {
            push_model_fk(
                &route.model_fk,
                route.reasoning_effort,
                route.max_tokens,
                &mut seen_ids,
                &mut raw_candidates,
            )?;
        }
    }

    // Filter by capability requirements.
    let filtered: Vec<ModelCandidate> = raw_candidates
        .into_iter()
        .filter(|c| {
            (!reqs.needs_tools || c.model.supports_tools)
                && (!reqs.needs_vision || c.model.supports_vision)
        })
        .collect();

    if filtered.is_empty() {
        return Err(AppError::new(
            AppErrorCode::NeedsConfiguration,
            format!(
                "No usable LLM model configured for agent '{}' matching requirements (tools={}, vision={}). Configure a provider and model in Settings.",
                agent.role, reqs.needs_tools, reqs.needs_vision
            ),
        )
        .with_key("errors.provider.noModelForAgent")
        .with_param("role", agent.role.clone()));
    }

    Ok(filtered)
}
