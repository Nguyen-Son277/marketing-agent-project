---
name: marketing-agent-mcp
description: Operate the Marketing Agent platform over MCP — search, read, and update company Knowledge Base documents, brief the Marketing Leader to plan and run campaigns, delegate specialist tasks directly to the 11 AI marketing agents, monitor live workflow DAG progress, and approve or unblock tasks. Use whenever the user asks to sync marketing docs, start a campaign, assign work to an AI marketing specialist, or check/unblock Marketing Agent tasks.
---

# Marketing Agent MCP Skill

Connect your external AI agent (**Claude Code, Claude Desktop, OpenAI Codex, Google Antigravity, Hermes, Cursor**) directly to **Marketing Agent** via Streamable HTTP MCP.

- **Company:** `{{COMPANY_NAME}}` (`{{COMPANY_ID}}`)
- **MCP Endpoint:** `{{ENDPOINT_URL}}`
- **Enabled Specialist Roles:** `{{ENABLED_ROLES}}`

---

## Core Rules

1. **Always inspect before writing or delegating:** Call `dashboard_summary` or `kb_search` / `kb_list` first so you understand existing brand docs, readiness status, and active work.
2. **Respect the 6 Knowledge Base categories** when creating or updating docs via `kb_upsert`:
   - `00-cong-ty` — Company profile, products, pricing, policies, OKRs
   - `10-brand` — Brand voice, tone, messaging pillars, visual guidelines
   - `20-thi-truong` — Market research, competitor audits, customer personas
   - `30-kenh` — Channel playbooks (SEO, WordPress, Social, Paid Ads, Email)
   - `40-du-lieu` — Analytics, GA4/GSC findings, campaign performance data
   - `90-ket-qua` — Final reports, retrospectives, validated campaign outcomes
3. **Never fabricate metrics, credentials, or URLs:** Ground every claim in `kb_search`, `kb_read`, `task_get`, or `content_tracker_read` outputs.
4. **Avoid blocking timeouts on multi-task campaigns:** When launching a full plan via `leader_run_plan`, keep default `wait: false` (background execution) and track completion via `workflow_status` or `task_list` + `task_get`.

---

## Workflow 1 — Read, Search & Update Knowledge Base Documents

Use this when the user wants to retrieve company information or push updated specs, guidelines, pricing, or research into Marketing Agent:

1. Call `kb_list` (optionally filtered by `category`) or `kb_search(query)` to locate existing documents.
2. Call `kb_read(path)` (or read resource `marketing://kb/{path}`) before modifying an existing file so you do not overwrite unrelated sections.
3. Call `kb_upsert(path, title, category, content, tags?)` with clean Markdown. The server automatically chunks and re-embeds the document for all AI agents.
4. Only call `kb_delete` when the user explicitly asks to remove a document.

---

## Workflow 2 — Brief the Marketing Leader & Run a Full Campaign

Use this when the user wants an end-to-end multi-agent campaign planned and orchestrated by the **Marketing Leader**:

1. Call `conversation_create(title?, language?)` (or `conversation_list` to resume an existing campaign).
2. Call `leader_send_message(conversationId, content)` including as many of the **6 BriefGate fields** as known:
   - **Objective** (Mục tiêu)
   - **KPI** (Chỉ số đo lường)
   - **Scope / Channels** (Phạm vi & kênh)
   - **Timeline / Deadline** (Thời hạn)
   - **Budget** (Ngân sách)
   - **Constraints** (Ràng buộc)
3. Inspect the returned `briefComplete` and `missingFields`. If `briefComplete` is `false`, either answer from user context or ask the user the exact `clarify.questions` and call `leader_send_message` again.
4. Once `briefComplete` is `true`, call `leader_plan(conversationId)` to generate and validate the specialist task DAG. Present the planned tasks to the user if confirmation is appropriate.
5. Call `leader_run_plan(conversationId)` (defaults to `wait: false`, returns `queued: true` + `taskIds`).
6. Track progress with `workflow_status(conversationId)` and inspect deliverables via `task_get(taskId)`.
7. Once tasks finish, call `leader_generate_report(conversationId)` to compile and persist the 7-section executive report.

---

## Workflow 3 — Delegate a Task Directly to a Specialist Agent

Use this for focused single-specialist requests (skipping BriefGate):

1. Call `team_list_agents` to confirm the target `role` is `enabled` and has a configured LLM model (e.g. `market-research`, `seo-technical`, `content-writer`, `web-technical`, `social-media`, `paid-media`, `email-crm`, `design-video`, `analytics`, `community-care`).
2. Call `office_dispatch_task(assigneeRole, title, briefMd, priority?, deadline?)` where `priority` is `1` (urgent) to `4` (low), default `3`.
3. Track execution using `task_get(taskId)` — read `status`, `resultMd`, `artifacts`, and `messages` (inter-agent Q&A logs).

---

## Workflow 4 — Monitor Work, Review Deliverables & Unblock Tasks

Use this when checking campaign health or resolving tasks awaiting human input:

1. Call `dashboard_summary` to inspect `setupReadiness`, `actionItems` (tasks in `review`/`blocked`, budget alerts), active runs, and today's cost.
2. Call `task_list(status?)` (e.g. `status: "blocked"` or `"review"`) and `task_get(taskId)` to read the full deliverable, artifacts, and inter-agent Q&A thread.
3. **If a task is `blocked` awaiting user clarification** (from two-tier `agent_escalate`):
   - Share the exact questions in `resultMd` with the user (or answer if the user already provided the facts).
   - Call `task_respond(taskId, answer, resumeDownstream: true)` to supply the answer, re-run the task, and automatically unblock dependent downstream tasks.
4. **If a task needs review or revision:**
   - Call `task_review(taskId, decision: "approve" | "request_changes" | "cancel", note?, autoRerun?)`.
   - Use `task_run(taskId)` to manually re-run any `assigned`, `blocked`, `failed`, or `draft` task.

### Workflow 5: Audit Website SEO Performance via Google Search Console & Refresh/Create Content

1. Call `gsc_list_properties()` to discover which websites/projects are connected to Google Search Console.
2. Call `gsc_opportunities(propertyId?, rangeDays: 28)` to retrieve prioritized, evidence-backed opportunities across 5 categories:
   - `striking_distance` (Pos 4–15) & `content_decay` (Clicks/rank drop) → refresh existing articles.
   - `low_ctr` (Pos ≤ 10 with weak CTR) → optimize title tag, meta description, and search-intent match.
   - `content_gap` (High impressions on weak/generic URL or Pos > 12) → write a dedicated new article.
   - `cannibalization` (≥ 2 URLs competing for the same keyword) → consolidate or differentiate intent.
3. For deeper keyword/page verification, call `gsc_query(siteUrl?, dimensions: ["query", "page"], urlFilter?, queryFilter?)`.
4. Hand off the selected opportunities directly to the Marketing Leader (`conversation_create` + `leader_send_message`) or dispatch to `seo-technical` / `content-writer` (`office_dispatch_task`) with the exact GSC metrics cited.

---

## Reference

See `references/tools-reference.md` for the complete parameter list of all 26 tools, 5 resources (`marketing://status`, `marketing://team`, `marketing://tasks`, `marketing://skill`, `marketing://kb/{path}`), and 4 prompts.
