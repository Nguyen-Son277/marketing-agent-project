# Marketing Agent MCP — Complete Tools, Resources & Prompts Reference

## Scopes

| Scope | Grants |
|---|---|
| `kb:read` | `kb_list`, `kb_search`, `kb_read`, `content_tracker_read`, `wordpress_sites`, `marketing://kb/{path}` |
| `kb:write` | `kb_upsert`, `kb_delete` |
| `leader:chat` | `conversation_list`, `conversation_create`, `conversation_get`, `leader_send_message`, `leader_plan`, `leader_run_plan`, `leader_generate_report` |
| `tasks:read` | `dashboard_summary`, `team_list_agents`, `workflow_status`, `task_list`, `task_get`, `gsc_list_properties`, `gsc_query`, `gsc_opportunities`, `marketing://status`, `marketing://team`, `marketing://tasks` |
| `tasks:manage` | `office_dispatch_task`, `task_review`, `task_respond`, `task_run` |

---

## Tools (26)

### Knowledge Base
- `kb_list({ category?, query?, limit? })` — List Knowledge Base documents (`category`: `00-cong-ty`..`90-ket-qua`).
- `kb_search({ query, topK? })` — Hybrid FTS5 + vector search across all company KB categories.
- `kb_read({ path?, id? })` — Read full Markdown content of one document by `path` or `id`.
- `kb_upsert({ path, title, category, content, tags? })` — Create or update a Markdown document and automatically re-chunk + re-embed it.
- `kb_delete({ id?, path? })` — Permanently delete a Knowledge Base document by `id` or `path`.

### Leader & Campaign Orchestration
- `conversation_list({ limit? })` — List recent Leader conversations with `phase`, `briefComplete`, `missingFields`, and task count.
- `conversation_create({ title?, language? })` — Start a new conversation (`language`: `"vi"` or `"en"`).
- `conversation_get({ conversationId })` — Fetch brief, messages, tasks, and token/cost totals for a conversation.
- `leader_send_message({ conversationId, content, answers? })` — Send a brief or clarification response to the Marketing Leader.
- `leader_plan({ conversationId })` — Ask the Leader to generate and validate a DAG task plan from a complete 6-field brief.
- `leader_run_plan({ conversationId, wait? })` — Launch the planned DAG tasks + ReviewGate (`wait: false` default runs asynchronously; set `wait: true` to block until finished).
- `leader_generate_report({ conversationId, title? })` — Compile and save the 7-section final Markdown report.

### Team & Direct Task Delegation
- `team_list_agents({})` — List all 11 company agents, roles, enabled state, model assignment, skills, and KB permissions.
- `office_dispatch_task({ assigneeRole, title, briefMd, priority?, deadline? })` — Preflight-checked direct dispatch to a specialist role (`priority`: `1` urgent .. `4` low).

### Work Monitoring, Review & Unblocking
- `dashboard_summary({})` — Return setup readiness, `actionItems` inbox, active in-process runs, task counts, and daily cost/limits.
- `workflow_status({ conversationId })` — Return live DAG snapshot (`tasks`, `dependencies`, `activeRuns`, `counts`, `usage`).
- `task_list({ status?, conversationId?, assigneeRole?, limit? })` — Filter and list company tasks.
- `task_get({ taskId })` — Read full task brief, `resultMd`, deliverable `artifacts`, inter-agent Q&A `messages`, `events`, and DAG edges.
- `task_review({ taskId, decision, note?, autoRerun? })` — Submit `"approve"`, `"request_changes"`, or `"cancel"` (set `autoRerun: true` with `request_changes` to immediately re-run).
- `task_respond({ taskId, answer, resumeDownstream? })` — Supply human clarification for a `blocked` task and resume it (`resumeDownstream: true` default).
- `task_run({ taskId })` — Queue execution/re-run for an `assigned`, `blocked`, `failed`, or `draft` task.

### Editorial SEO, Search Console & WordPress Context
- `content_tracker_read({ action?, sourceId?, website?, tab?, postId?, query?, offset?, limit? })` — Inspect connected Google Sheets editorial trackers and run SEO SOP audits.
- `wordpress_sites({})` — List configured WordPress sites and verified bridge/browser capabilities.
- `gsc_list_properties({})` — List Google Search Console properties bound to projects in this company and their auth status.
- `gsc_query({ siteUrl?, startDate?, endDate?, dimensions?, rowLimit?, urlFilter?, queryFilter? })` — Query live Google Search Console performance (keywords, pages, daily trends, or `["query", "page"]` pairs).
- `gsc_opportunities({ propertyId?, rangeDays?, kind?, forceSync? })` — Read prioritized SEO opportunities (`striking_distance`, `low_ctr`, `content_decay`, `content_gap`, `cannibalization`) for updating or creating content.

---

## Resources
- `marketing://status` — Live company dashboard summary + active runs (`application/json`)
- `marketing://team` — 11 agents with roles, status, and model assignments (`application/json`)
- `marketing://tasks` — Recent company tasks and status counts (`application/json`)
- `marketing://skill` — Live rendered `SKILL.md` for this company (`text/markdown`)
- `marketing://kb/{path}` — Direct Markdown content of any Knowledge Base document (`text/markdown`)

## Prompts
- `marketing_brief({ goal?, channel?, budget? })` — Guided 6-field brief intake workflow with the Marketing Leader.
- `delegate_specialist_task({ role?, objective? })` — Guided direct specialist task dispatch & verification flow.
- `kb_sync_document({ topic?, category? })` — Safe search → read → upsert workflow for updating company KB docs.
- `monitor_and_unblock_work({ conversationId? })` — Check action inbox, live DAG, and unblock paused tasks.
