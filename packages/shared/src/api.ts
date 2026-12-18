/**
 * API contracts relied on by the web client.
 *
 * The HTTP route layer (`apps/server/src/routes`) and the web UI (`apps/web`)
 * evolve together; keeping payload shapes pinned here ensures both sides agree.
 *
 * General conventions:
 *  - All success responses are JSON (except SSE streams and static assets).
 *  - All error responses have the shape `{ error: { code, message, details? } }`,
 *    where `code` is an `AppErrorCode` from `packages/shared/src/errors.ts`.
 *  - `companyId` never belongs in a write body; it comes from the URL path and
 *    is checked against company membership before handlers run.
 */

import type {
  AgentRole,
  ArtifactKind,
  CompanyRole,
  ConversationPhase,
  IntegrationKind,
  MessageAuthorKind,
  ModelTier,
  ProviderKind,
  RunStatus,
  TaskStatus,
  AgencyRole,
  CampaignChannel,
  CampaignItemStatus,
  CampaignStatus,
  ConsentStatus,
  ExecutionJobStatus,
} from '@marketing-agent/shared'
import type { ChatMode } from './ideas.ts'

/* ----------------------------------------------------------------- common */

export interface ErrorEnvelope {
  readonly error: {
    readonly code: string
    /** Translated using the request's `Accept-Language` header. */
    readonly message: string
    /**
     * Translation key so the browser can re-translate for the active UI locale.
     *
     * Both `message` and `messageKey` are returned because `Accept-Language` is
     * only sent when the request fires, while the user may switch UI languages
     * afterwards without re-fetching.
     */
    readonly messageKey?: string
    readonly messageParams?: Record<string, string | number>
    readonly details?: unknown
  }
}

/**
 * Rename a company's display name.
 *
 * `slug` is intentionally immutable: it names the on-disk knowledge directory
 * (`<kbRoot>/<slug>/kb`) and serves as a lookup key for indexed documents.
 * Changing the slug would orphan existing documents, so display name and path
 * are kept decoupled.
 */
export interface UpdateCompanyBody {
  readonly name: string
}

export interface CompanySummary {
  readonly id: string
  readonly name: string
  readonly slug: string
  readonly role: CompanyRole
}

export interface CompanyMemberView {
  readonly id: string
  readonly userId: string
  readonly email: string
  readonly name: string
  readonly role: CompanyRole
  readonly createdAt: string
}

export interface CompanyMembersResponse {
  readonly members: readonly CompanyMemberView[]
}

export interface MeResponse {
  readonly user: {
    readonly id: string
    readonly email: string
    readonly name: string
    readonly isAdmin: boolean
    readonly approvalStatus: 'pending' | 'approved'
    readonly accountType: 'user' | 'employee'
    readonly mustChangePassword: boolean
  }
  readonly companies: readonly CompanySummary[]
}

export type AdminUserView = MeResponse['user'] & {
  readonly createdAt: string
  readonly approvedAt: string | null
}

export interface AdminUsersResponse {
  readonly users: readonly AdminUserView[]
  readonly total: number
  readonly page: number
  readonly pageSize: number
}


/* ------------------------------------------------------------------- team */

/** An agent in the company team, combining its definition and company-level preset. */
export interface TeamMemberView {
  readonly agentDefId: string
  readonly role: AgentRole
  readonly name: string
  readonly displayName: string
  readonly description: string
  readonly enabled: boolean
  readonly isLeader: boolean
  readonly tier: ModelTier
  /**
   * `llm_models.id` of the preset's explicit model, or null when the agent relies
   * on a tier route. This is the value a client must send back to change the model,
   * so it is exposed directly rather than only via `modelLabel`.
   */
  readonly modelFk: string | null
  readonly modelId: string | null
  readonly modelLabel: string | null
  readonly providerName: string | null
  /**
   * Ordered fallback models tried when the primary model fails. Empty means no
   * fallbacks are configured; the system does not pick one automatically.
   */
  readonly fallbackModelFks: readonly string[]
  readonly reasoningEffort: string | null
  readonly maxTokens: number | null
  readonly contextBudgetTokens: number
  readonly requireApproval: boolean
  readonly skills: readonly { readonly name: string; readonly description: string; readonly category: string }[]
  readonly tools: readonly string[]
  readonly knowledge: readonly { readonly category: string; readonly canRead: boolean; readonly canWrite: boolean }[]
}

export interface TeamResponse {
  readonly members: readonly TeamMemberView[]
  /** All skills known to the system, presented for selection in the UI. */
  readonly availableSkills: readonly { readonly name: string; readonly description: string; readonly category: string }[]
  /** Tools available in this deployment, including whether each requires approval. */
  readonly availableTools: readonly { readonly name: string; readonly description: string; readonly requiresApproval: boolean }[]
  readonly models: readonly ModelOptionView[]
}

export interface ModelOptionView {
  readonly id: string
  readonly modelId: string
  readonly label: string
  /** Provider `id`, allowing the UI to distinguish models that share an ID across URLs. */
  readonly providerId: string
  readonly providerName: string
  readonly enabled: boolean
  readonly contextWindow: number
  readonly supportsTools: boolean
  readonly supportsVision?: boolean
  readonly costInPerMtok: number
  readonly costOutPerMtok: number
  /** Number of routes, presets, or fallbacks referencing this model; cannot delete while > 0. */
  readonly usedByAgentCount: number
}

/**
 * Request bodies for Settings write endpoints. Defined here because both client
 * and server must agree on the exact field names.
 */
export interface CreateProviderBody {
  readonly name: string
  readonly kind: ProviderKind
  readonly baseUrl: string
  /** Optional initial API key. Sent only on creation; never returned by the server. */
  readonly apiKey?: string
  readonly apiKeyLabel?: string
  readonly keyUsageMode?: 'failover' | 'round_robin'
  readonly extra?: Record<string, unknown>
  readonly enabled?: boolean
}

/** Updating a provider does not accept API keys; keys are managed individually. */
export interface UpdateProviderBody {
  readonly name?: string
  readonly kind?: ProviderKind
  readonly baseUrl?: string
  readonly keyUsageMode?: 'failover' | 'round_robin'
  readonly extra?: Record<string, unknown>
  readonly enabled?: boolean
}

/** API key metadata exposed to the UI: label and hint only, never the raw secret. */
export interface ProviderKeyView {
  readonly id: string
  readonly label: string
  readonly hint: string | null
  readonly priority: number
  readonly enabled: boolean
}

export interface CreateProviderKeyBody {
  readonly label: string
  readonly apiKey: string
  readonly priority?: number
  readonly enabled?: boolean
}

export interface UpdateProviderKeyBody {
  readonly label?: string
  readonly apiKey?: string
  readonly priority?: number
  readonly enabled?: boolean
}

/** A model discovered from `GET {baseUrl}/models` that has not yet been saved. */
export interface FetchedModelView {
  readonly modelId: string
  readonly label: string
  /** Whether this model already exists for the provider, so the UI can disable duplicates. */
  readonly alreadyAdded: boolean
}

export interface FetchModelsResponse {
  readonly ok: boolean
  readonly message: string
  readonly latencyMs: number
  readonly models: readonly FetchedModelView[]
}

export interface ImportModelsBody {
  readonly models: readonly {
    readonly modelId: string
    readonly label?: string
    readonly contextWindow?: number
    readonly maxOutput?: number
    readonly supportsTools?: boolean
    readonly supportsVision?: boolean
    readonly costInPerMtok?: number
    readonly costOutPerMtok?: number
  }[]
}

export interface ImportModelsResponse {
  readonly created: readonly ModelOptionView[]
  readonly skipped: readonly string[]
}

export interface PurgeModelsResponse {
  readonly deleted: number
}

export interface CreateModelBody {
  readonly providerId: string
  readonly modelId: string
  readonly label: string
  readonly contextWindow?: number
  readonly maxOutput?: number
  readonly supportsTools?: boolean
  readonly supportsVision?: boolean
  readonly costInPerMtok?: number
  readonly costOutPerMtok?: number
}

/** Tier route mapping an agent and capability tier to a specific model. */
export interface UpsertRouteBody {
  readonly agentDefId: string
  readonly tier: ModelTier
  readonly modelFk: string
  readonly reasoningEffort?: string | null
  readonly maxTokens?: number | null
  readonly priority?: number
}

/** Payload for updating a team member; matches `updateTeamMemberSchema` in shared. */
export interface UpdateTeamMemberBody {
  readonly enabled?: boolean
  readonly modelFk?: string | null
  /** Ordered list of fallback models; pass `[]` to clear all fallbacks. */
  readonly fallbackModelFks?: readonly string[]
  readonly tier?: ModelTier
  readonly reasoningEffort?: string | null
  readonly maxTokens?: number | null
  readonly contextBudgetTokens?: number
  readonly requireApproval?: boolean
  readonly skills?: readonly string[]
  readonly tools?: readonly string[]
  readonly knowledge?: readonly { readonly category: string; readonly canRead: boolean; readonly canWrite: boolean }[]
}

export interface UpsertIntegrationBody {
  readonly kind: IntegrationKind
  readonly name: string
  /** Integration secrets; encrypted by the server before storage and never returned. */
  readonly config: Record<string, unknown>
}

/* -------------------------------------------------------------- knowledge */

export interface KnowledgeDocumentView {
  readonly id: string
  readonly path: string
  readonly title: string
  readonly category: string
  readonly tags: readonly string[]
  readonly version: number
  readonly source: string
  readonly updatedAt: string
  /** Last time the document's content (not metadata) changed. */
  readonly contentUpdatedAt?: string
  /** Replacement document id when superseded by a newer document. */
  readonly supersededBy?: string | null
  readonly supersededAt?: string | null
  /** Metadata present only for uploaded documents; internal storage keys are never exposed. */
  readonly originalName?: string | null
  readonly mimeType?: string | null
  readonly sizeBytes?: number | null
  readonly imageProduct?: string | null
  readonly imageBrand?: string | null
  readonly imageDescription?: string | null
  readonly imageAnalysisStatus?: 'none' | 'pending' | 'running' | 'ready' | 'failed'
  readonly imageAnalysisError?: string | null
  readonly classificationStatus?: 'pending' | 'running' | 'ready' | 'failed'
  readonly classificationError?: string | null
  readonly categories?: readonly string[]
  readonly sectionCount?: number
  readonly chunkCount?: number
  readonly classificationNextAttemptAt?: string | null
  /** Whether embeddings exist; false means search falls back to lexical matching only. */
  readonly indexed: boolean
  /**
   * Source content. List responses retain legacy Markdown document content for
   * backward compatibility; uploaded files return an empty string in list views
   * and load full content via the document detail endpoint.
   */
  readonly content: string
}

export interface KnowledgeSectionView {
  readonly id: string
  readonly title: string
  readonly category: string
  readonly tags: readonly string[]
  readonly confidence: number
  readonly startOffset: number
  readonly endOffset: number
  readonly assignmentSource: 'ai' | 'manual'
}

export interface KnowledgeResponse {
  readonly documents: readonly KnowledgeDocumentView[]
  readonly categories: readonly { readonly code: string; readonly label: string; readonly count: number }[]
  /** embedded counts documents with vectors for every chunk, not individual vectors. */
  readonly stats: { readonly documents: number; readonly chunks: number; readonly embedded: number }
}

export interface ReindexResponse {
  readonly queued?: number
  readonly processing?: number
  readonly classificationFailed?: number
  readonly indexed: number
  readonly skipped: number
  readonly chunks: number
  readonly errors: readonly string[]
}

export type KnowledgeSourceKind = 'upload' | 'manual' | 'agent' | 'seed'

export type KnowledgeHealthStatus = 'ready' | 'keyword_only' | 'processing' | 'failed' | 'empty' | 'superseded'

export interface KnowledgeDocRefView {
  readonly id: string
  readonly title: string
  readonly path: string
}

export interface KnowledgeSimilarDocView {
  readonly id: string
  readonly title: string
  readonly path: string
  readonly originalName: string | null
  readonly category: string
  readonly contentUpdatedAt: string
}

export type KnowledgeCoverageLevel = 'rich' | 'partial' | 'empty'

export interface KnowledgeAgentRefView {
  readonly role: string
  readonly displayName: string
}

export interface KnowledgeProfileAgentView {
  readonly role: string
  readonly displayName: string
  readonly enabled: boolean
  readonly knowledgeRead: readonly string[]
  readonly knowledgeWrite: readonly string[]
}

export interface KnowledgeProfileItemView {
  readonly id: string
  readonly kind: 'document' | 'section'
  readonly documentId: string
  readonly sectionId: string | null
  readonly title: string
  readonly documentTitle: string
  readonly path: string
  readonly originalName: string | null
  readonly mimeType: string | null
  readonly sizeBytes: number | null
  readonly category: string
  readonly tags: readonly string[]
  readonly source: string
  readonly sourceKind: KnowledgeSourceKind
  readonly sourceAgentRole: string | null
  readonly version: number
  readonly updatedAt: string
  readonly contentUpdatedAt: string
  readonly isNewestInCategory: boolean
  readonly isSuperseded: boolean
  readonly supersededBy: KnowledgeDocRefView | null
  readonly supersededAt: string | null
  readonly supersedes: readonly KnowledgeDocRefView[]
  readonly isStale: boolean
  readonly healthStatus: KnowledgeHealthStatus
  readonly indexed: boolean
  readonly classificationStatus: 'pending' | 'running' | 'ready' | 'failed' | null
  readonly classificationError: string | null
  readonly confidence: number | null
  readonly assignmentSource: 'ai' | 'manual' | null
  readonly chunkCount: number
  readonly embeddedCount: number
  readonly tokenCount: number
  readonly headings: readonly string[]
  readonly excerpt: string
  readonly content: string
  readonly contentTruncated: boolean
  readonly totalChars: number
}

export interface KnowledgeProfileCategoryView {
  readonly code: string
  readonly label: string
  readonly description: string
  readonly status: KnowledgeCoverageLevel
  readonly itemCount: number
  readonly supersededCount: number
  readonly documentCount: number
  readonly sectionCount: number
  readonly chunkCount: number
  readonly tokenCount: number
  readonly lastUpdatedAt: string | null
  readonly readers: readonly KnowledgeAgentRefView[]
  readonly writers: readonly KnowledgeAgentRefView[]
  readonly items: readonly KnowledgeProfileItemView[]
}

export interface KnowledgeProductImageSummaryView {
  readonly id: string
  readonly title: string
  readonly path: string
  readonly originalName: string | null
  readonly sizeBytes: number | null
  readonly product: string | null
  readonly brand: string | null
  readonly description: string | null
  readonly tags: readonly string[]
  readonly analysisStatus: 'none' | 'pending' | 'running' | 'ready' | 'failed'
  readonly analysisError: string | null
  readonly updatedAt: string
}

export interface KnowledgeHealthAlertView {
  readonly kind: 'empty_category' | 'failed_classification' | 'unembedded' | 'stale_documents' | 'empty_content'
  readonly severity: 'error' | 'warning' | 'info'
  readonly category: string | null
  readonly count: number
  readonly documentIds: readonly string[]
}

export interface KnowledgeDigestFactView {
  readonly fact: string
  readonly sourcePath: string
  readonly documentId: string | null
}

export interface KnowledgeDigestCategoryView {
  readonly code: string
  readonly status: KnowledgeCoverageLevel
  readonly headline: string
  readonly keyFacts: readonly KnowledgeDigestFactView[]
}

export interface KnowledgeDigestConflictSourceView {
  readonly path: string
  readonly documentId: string | null
  readonly excerpt: string
}

export interface KnowledgeDigestConflictView {
  readonly topic: string
  readonly description: string
  readonly severity: 'high' | 'medium' | 'low'
  readonly sources: readonly KnowledgeDigestConflictSourceView[]
}

export interface KnowledgeDigestGapView {
  readonly category: string
  readonly title: string
  readonly reason: string
  readonly priority: 'high' | 'medium' | 'low'
}

export interface KnowledgeDigestView {
  readonly locale: string
  readonly sourceFingerprint: string
  readonly isStale: boolean
  readonly documentCount: number
  readonly summaryMd: string
  readonly categories: readonly KnowledgeDigestCategoryView[]
  readonly conflicts: readonly KnowledgeDigestConflictView[]
  readonly gaps: readonly KnowledgeDigestGapView[]
  readonly modelId: string | null
  readonly tokensIn: number
  readonly tokensOut: number
  readonly costUsd: number
  readonly generatedAt: string
}

export interface KnowledgeProfileOverviewView {
  readonly totalDocuments: number
  readonly totalSections: number
  readonly totalChunks: number
  readonly totalTokens: number
  readonly embeddedDocuments: number
  readonly readyDocuments: number
  readonly keywordOnlyDocuments: number
  readonly processingDocuments: number
  readonly failedDocuments: number
  readonly staleDocuments: number
  readonly supersededDocuments: number
  readonly productImageCount: number
  readonly productImageReadyCount: number
  readonly coveredCategories: number
  readonly totalCategories: number
  readonly coveragePercent: number
  readonly bySource: {
    readonly upload: number
    readonly manual: number
    readonly agent: number
    readonly seed: number
  }
}

export interface KnowledgeProfileResponse {
  readonly companyId: string
  readonly generatedAt: string
  readonly currentFingerprint: string
  readonly staleThresholdDays: number
  readonly overview: KnowledgeProfileOverviewView
  readonly categories: readonly KnowledgeProfileCategoryView[]
  readonly productImages: readonly KnowledgeProductImageSummaryView[]
  readonly alerts: readonly KnowledgeHealthAlertView[]
  readonly digest: KnowledgeDigestView | null
  readonly agents: readonly KnowledgeProfileAgentView[]
}

export interface KnowledgeDigestResponse {
  readonly digest: KnowledgeDigestView
}

export interface KnowledgeSearchHitView {
  readonly chunkId: string
  readonly documentId: string
  readonly path: string
  readonly title: string
  readonly category: string
  readonly sectionId: string | null
  readonly headingPath: string | null
  readonly headingUrl: string | null
  readonly text: string
  readonly score: number
  readonly lexicalRank: number | null
  readonly vectorRank: number | null
  readonly source: string
  readonly originalName: string | null
  readonly updatedAt: string
  readonly isNewest: boolean
}

export interface KnowledgeSearchResponse {
  readonly query: string
  readonly agentRole: string | null
  readonly allowedCategories: readonly string[]
  readonly embeddingModel: string
  readonly hits: readonly KnowledgeSearchHitView[]
}

/* ------------------------------------------------------------------- chat */

export interface ConversationView {
  readonly id: string
  readonly title: string
  /** Language agents use to respond in this conversation (`'vi'` or `'en'`). */
  readonly language: string
  readonly phase: ConversationPhase
  readonly briefComplete: boolean
  readonly missingFields: readonly string[]
  readonly createdAt: string
  readonly updatedAt: string
  readonly costUsd: number
}

export interface MessageView {
  readonly id: string
  readonly role: 'user' | 'assistant' | 'system'
  readonly authorKind: MessageAuthorKind
  readonly authorAgent: string | null
  readonly contentMd: string
  readonly attachments?: readonly import('./chat-attachments.ts').ChatAttachmentView[]
  readonly meta: unknown
  /**
   * Structured clarification card when this message asks clarifying questions.
   *
   * Derived from `meta` at the API boundary rather than parsed in the UI: `meta`
   * is typed as `unknown` and shared across other features, so direct UI parsing
   * would silently break on shape changes. The API validates it and returns
   * `undefined` when it does not match.
   */
  readonly clarify?: ClarificationRequest
  readonly tokensIn: number
  readonly tokensOut: number
  readonly costUsd: number
  readonly createdAt: string
}

/* ---------------------------------------------- structured clarification */

/** Selection mode for a clarification question: single choice or multi-select. */
export type ClarificationInputMode = 'single' | 'multi'

export interface ClarificationOption {
  /**
   * Stable identifier submitted back when the user selects this option.
   *
   * Separated from `label` because display copy can change (typo fixes, locale
   * changes) while the server needs a deterministic key to map answers onto
   * brief fields.
   */
  readonly id: string
  /** Display label already rendered in the conversation's language at ask time. */
  readonly label: string
  readonly hint?: string
  /** Meaningful only when `inputMode` is `multi`: selecting this option excludes others. */
  readonly exclusive?: boolean
}

export interface ClarificationQuestion {
  /** Brief field populated by this answer for deterministic server-side mapping. */
  readonly field: string
  readonly question: string
  readonly helper?: string
  readonly inputMode: ClarificationInputMode
  readonly options: readonly ClarificationOption[]
  /**
   * Effectively always `true`: users must always have a way to type their own
   * answer even when none of the suggested options fit.
   */
  readonly allowCustom: boolean
}

/** Leader's clarification request attached to a message to render the picker card. */
export interface ClarificationRequest {
  readonly intro: string
  readonly questions: readonly ClarificationQuestion[]
}

/** User's submitted answer for a single clarification question. */
export interface ClarificationAnswer {
  readonly field: string
  readonly optionIds: readonly string[]
  /** Optional custom free-text response appended to the selected options. */
  readonly custom?: string
}

/** Request payload for sending a user message to the Marketing Leader. */
export interface SendMessageBody {
  readonly content: string
  readonly mode?: ChatMode
  readonly autoPlan?: boolean
  readonly answers?: readonly ClarificationAnswer[]
  readonly attachmentIds?: readonly string[]
}

/** Result of one chat turn: the Leader's reply along with updated brief state. */
export interface SendMessageResponse {
  readonly conversation: ConversationView
  readonly reply: MessageView
  readonly briefComplete: boolean
  readonly missingFields: readonly string[]
  readonly phase: ConversationPhase
  readonly costUsd: number
  /** Clarification questions for this turn when the brief still has missing fields. */
  readonly clarify?: ClarificationRequest
}

export interface ConversationDetailResponse {
  readonly conversation: ConversationView
  readonly messages: readonly MessageView[]
  readonly tasks: readonly TaskView[]
  readonly costUsd: number
  readonly usage: { readonly tokensIn: number; readonly tokensOut: number; readonly runs: number }
  /** True when the server currently has an active background plan execution running for this conversation. */
  readonly isExecuting?: boolean
}

/** Response returned by `POST /api/conversations/:id/run?async=true` (HTTP 202 Accepted). */
export interface RunConversationAsyncResponse {
  readonly accepted: boolean
  readonly conversationId: string
  readonly phase: ConversationPhase
}

/** Server-Sent Event pushed on the conversation stream; matches `OrchestratorEventType`. */
export type StreamEventType =
  | 'leader.thinking'
  | 'leader.replied'
  | 'brief.updated'
  | 'plan.created'
  | 'task.updated'
  | 'agent.started'
  | 'tool.called'
  | 'artifact.created'
  | 'agent.message'
  | 'review.completed'
  | 'report.created'
  | 'execution.completed'
  | 'execution.failed'
  | 'warning'
  | 'conversation.updated'
  | 'run.started'
  | 'run.finished'
  | 'model.started'
  | 'model.finished'
  | 'run.retrying'
  | 'tool.started'
  | 'tool.finished'

/* ------------------------------------------------------------------ tasks */

export interface TaskView {
  readonly id: string
  readonly title: string
  readonly briefMd: string
  readonly status: TaskStatus
  readonly priority: number
  readonly assigneeRole: AgentRole | null
  readonly assigneeName: string | null
  readonly dependsOn: readonly string[]
  readonly blocks: readonly string[]
  readonly resultMd: string | null
  readonly deliverableSpec: string | null
  readonly revisionCount: number
  readonly deadline: string | null
  readonly artifactIds: readonly string[]
  readonly createdAt: string
  readonly updatedAt: string
}

export interface TaskDetailResponse {
  readonly task: TaskView
  readonly events: readonly { readonly id: string; readonly kind: string; readonly payload: unknown; readonly createdAt: string }[]
  readonly artifacts: readonly ArtifactView[]
  readonly messages: readonly { readonly id: string; readonly fromAgent: string; readonly toAgent: string; readonly kind: string; readonly contentMd: string; readonly createdAt: string }[]
}

export interface TaskListResponse {
  readonly tasks: readonly TaskView[]
  readonly counts: Readonly<Record<TaskStatus, number>>
}

export interface ArtifactView {
  readonly id: string
  readonly taskId: string | null
  readonly name: string
  readonly kind: ArtifactKind
  readonly content: string | null
  readonly path: string | null
  readonly meta: unknown
  readonly createdAt: string
}

/** Approve, request changes on, or cancel a task awaiting review. */
export interface ReviewTaskResponse {
  readonly task: TaskView
  readonly decision: 'approve' | 'request_changes' | 'cancel'
}

/** Response returned when manually queuing a task for execution or re-run. */
export interface RunTaskResponse {
  readonly task: TaskView
  readonly queued: boolean
}

/** Request payload to supply human clarification for a blocked or waiting task and resume it. */
export interface RespondTaskBody {
  readonly answer: string
  readonly resumeDownstream?: boolean
}

/** Response returned after recording user clarification and queuing task resumption. */
export interface RespondTaskResponse {
  readonly task: TaskView
  readonly queued: boolean
  readonly downstreamCount: number
}

/* --------------------------------------------------------------- settings */

export interface ProviderView {
  readonly id: string
  readonly name: string
  readonly kind: ProviderKind
  readonly baseUrl: string
  readonly keyUsageMode: 'failover' | 'round_robin'
  readonly enabled: boolean
  readonly isGlobal: boolean
  readonly apiKeyConfigured: boolean
  readonly apiKeyHint: string | null
  /** All keys configured for this provider URL so the UI can manage them individually. */
  readonly keys: readonly ProviderKeyView[]
  readonly models: readonly ModelOptionView[]
}

export interface ProvidersResponse {
  readonly providers: readonly ProviderView[]
}

export interface ProviderTestResponse {
  readonly ok: boolean
  readonly message: string
  readonly latencyMs: number
  readonly modelsSeen?: number
}

export interface IntegrationTestResponse {
  readonly ok: boolean
  readonly message: string
  readonly status: string
  readonly latencyMs: number
}

export interface IntegrationView {
  readonly id: string
  readonly kind: IntegrationKind
  readonly name: string
  readonly status: string
  readonly configured: boolean
  readonly lastCheckAt: string | null
}

export interface IntegrationsResponse {
  readonly integrations: readonly IntegrationView[]
}

export interface ModelRouteView {
  readonly id: string
  readonly agentDefId: string
  readonly role: AgentRole
  readonly tier: ModelTier
  readonly modelFk: string
  readonly modelLabel: string
  readonly reasoningEffort: string | null
  readonly maxTokens: number | null
  readonly priority: number
}

export interface LimitsView {
  readonly dailyCostUsd: number
  readonly taskCostUsd: number
  readonly maxStepsPerRun: number
  readonly maxPeerRounds: number
  readonly maxRevisionsPerTask: number
  readonly maxParallelTasks: number
  /** Cost consumed in the past 24 hours, used to render the daily progress bar. */
  readonly usedTodayUsd: number
}

/* ------------------------------------------------------------------ costs */

export interface CostDayRow {
  readonly day: string
  readonly agentDefId: string
  readonly modelId: string
  readonly tokensIn: number
  readonly tokensOut: number
  readonly costUsd: number
  readonly runs: number
}

export interface CostAgentRow {
  readonly agentDefId: string
  readonly agentName?: string | null
  readonly agentRole?: AgentRole | null
  readonly costUsd: number
  readonly runs: number
  readonly tokens: number
}

export interface CostsResponse {
  readonly totals: { readonly tokensIn: number; readonly tokensOut: number; readonly costUsd: number; readonly runs: number }
  readonly limits?: { readonly dailyCostUsd: number; readonly taskCostUsd: number; readonly usedTodayUsd: number }
  readonly daily: readonly CostDayRow[]
  readonly byAgent: readonly CostAgentRow[]
  readonly runs: readonly RunView[]
}

export interface RunView {
  readonly id: string
  readonly taskId: string | null
  readonly agentDefId: string
  readonly agentName?: string | null
  readonly agentRole?: AgentRole | null
  readonly modelId: string | null
  readonly status: RunStatus
  readonly tokensIn: number
  readonly tokensOut: number
  readonly costUsd: number
  readonly latencyMs: number
  readonly steps: number
  readonly error: string | null
  readonly createdAt: string
}

/* ---------------------------------------------------------------- diagram */

/** A single node in the agent team diagram. */
export interface DiagramNode {
  readonly id: string
  readonly role: AgentRole
  readonly label: string
  readonly layer: 'leader' | 'research' | 'content' | 'channel' | 'measure'
  readonly enabled: boolean
  readonly modelLabel: string | null
  readonly tier: ModelTier
  readonly skills: readonly string[]
  readonly tools: readonly string[]
  readonly knowledgeRead: readonly string[]
  readonly knowledgeWrite: readonly string[]
}

export interface DiagramEdge {
  readonly from: string
  readonly to: string
  readonly kind: 'delegates' | 'hands_off' | 'peer' | 'reads' | 'uses'
  readonly label?: string
}

export interface DiagramResponse {
  readonly nodes: readonly DiagramNode[]
  readonly edges: readonly DiagramEdge[]
  readonly workflow: readonly { readonly id: string; readonly title: string; readonly description: string }[]
  readonly knowledge: readonly { readonly code: string; readonly label: string; readonly owners: readonly AgentRole[] }[]
}

/* -------------------------------------------------------------- dashboard */

export interface DashboardSetupReadiness {
  readonly hasProvider: boolean
  readonly hasModel: boolean
  readonly leaderHasModel: boolean
  readonly agentsWithModelCount: number
  readonly agentsEnabledCount: number
  readonly hasKnowledgeDocs: boolean
  readonly ready: boolean
}

export interface DashboardActionItem {
  readonly id: string
  readonly kind:
    | 'task_review'
    | 'task_blocked'
    | 'wordpress_approval'
    | 'browser_human'
    | 'kb_failed'
    | 'budget_alert'
    | 'customer_email'
  readonly severity: 'info' | 'warning' | 'error'
  readonly title: string
  readonly detail: string
  readonly link: string
  readonly count?: number
  readonly at?: string | null
}

export interface DashboardResponse {
  readonly company: { readonly id: string; readonly name: string; readonly slug: string; readonly role: CompanyRole }
  readonly counts: {
    readonly tasks: Readonly<Record<TaskStatus, number>>
    readonly conversations: number
    readonly documents: number
    readonly agentsEnabled: number
    readonly agentsTotal: number
  }
  readonly cost: { readonly today: number; readonly last30Days: number; readonly limitPerDay: number }
  readonly setupReadiness?: DashboardSetupReadiness
  readonly actionItems?: readonly DashboardActionItem[]
  readonly recentActivity: readonly { readonly at: string; readonly kind: string; readonly summary: string }[]
}

/* ---------------------------------------------------------- CampaignLoop */

export interface AgencyView {
  readonly id: string
  readonly name: string
  readonly slug: string
  readonly role: AgencyRole
  readonly createdAt: string
}

export interface AgencyClientView {
  readonly id: string
  readonly name: string
  readonly slug: string
  readonly role: CompanyRole | null
  readonly campaignCount: number
  readonly activeCampaigns: number
  readonly queuedJobs: number
}

export interface AgencyResponse {
  readonly agency: AgencyView
  readonly clients: readonly AgencyClientView[]
}

export interface AgencyMemberView {
  readonly userId: string
  readonly name: string
  readonly email: string
  readonly role: AgencyRole
  readonly createdAt: string
}

export interface AutomationPolicyView {
  readonly companyId: string
  readonly enabled: boolean
  readonly timezone: string
  readonly channels: readonly CampaignChannel[]
  readonly maxPostsPerDay: number
  readonly maxEmailsPerDay: number
  readonly allowedHosts: readonly string[]
  readonly quietStart: string | null
  readonly quietEnd: string | null
  readonly killSwitch: boolean
  readonly version: number
  readonly updatedAt: string
}

export interface CampaignItemView {
  readonly id: string
  readonly channel: CampaignChannel
  readonly title: string
  readonly content: string
  readonly link: string | null
  readonly audienceId: string | null
  readonly scheduledAt: string | null
  readonly status: CampaignItemStatus
  readonly providerRef: string | null
  readonly idempotencyKey: string
  readonly createdAt: string
  readonly updatedAt: string
}

export interface CampaignView {
  readonly id: string
  readonly companyId: string
  readonly name: string
  readonly status: CampaignStatus
  readonly timezone: string
  readonly objective: string | null
  readonly createdAt: string
  readonly updatedAt: string
  readonly items: readonly CampaignItemView[]
}

export interface AudienceView {
  readonly id: string
  readonly name: string
  readonly contactCount: number
  readonly optedInCount: number
  readonly unsubscribedCount: number
  readonly createdAt: string
}

export interface AudienceContactView {
  readonly id: string
  readonly audienceId: string
  readonly email: string
  readonly name: string | null
  readonly consentStatus: ConsentStatus
  readonly source: string | null
  readonly consentAt: string | null
  readonly unsubscribedAt: string | null
}

export interface ExecutionJobView {
  readonly id: string
  readonly campaignItemId: string
  readonly status: ExecutionJobStatus
  readonly runAt: string
  readonly attempts: number
  readonly providerRequestId: string | null
  readonly error: string | null
  readonly updatedAt: string
}

export interface ExecutionAttemptView {
  readonly id: string
  readonly jobId: string
  readonly attempt: number
  readonly status: ExecutionJobStatus
  readonly providerRequestId: string | null
  readonly error: string | null
  readonly startedAt: string
  readonly finishedAt: string | null
}

export interface MetricSnapshotView {
  readonly id: string
  readonly campaignItemId: string
  readonly channel: CampaignChannel
  readonly metricDate: string
  readonly metrics: Record<string, number | string>
  readonly createdAt: string
}

export interface CampaignLoopResponse {
  readonly campaigns: readonly CampaignView[]
  readonly policy: AutomationPolicyView
  readonly audiences: readonly AudienceView[]
  readonly jobs: readonly ExecutionJobView[]
  readonly metrics: readonly MetricSnapshotView[]
}

/* --------------------------------------------------------- Inbound MCP */

/** Canonical permission scopes supported by inbound MCP access tokens. */
export const MCP_ACCESS_SCOPES = [
  'kb:read',
  'kb:write',
  'leader:chat',
  'tasks:read',
  'tasks:manage',
] as const

export type McpAccessScope = (typeof MCP_ACCESS_SCOPES)[number]

/** Sanitized metadata view of a company-scoped inbound MCP access token. */
export interface McpAccessTokenView {
  readonly id: string
  readonly companyId: string
  readonly name: string
  readonly keyPrefix: string
  readonly scopes: readonly McpAccessScope[]
  readonly actorUserId: string
  readonly lastUsedAt: string | null
  readonly expiresAt: string | null
  readonly revokedAt: string | null
  readonly createdAt: string
}

export interface McpTokensResponse {
  readonly tokens: readonly McpAccessTokenView[]
}

export interface CreateMcpTokenBody {
  readonly name: string
  readonly scopes?: readonly McpAccessScope[]
  readonly expiresInDays?: number | null
}

export interface CreateMcpTokenResponse {
  readonly token: McpAccessTokenView
  readonly plainToken: string
}

export interface McpSetupToolView {
  readonly name: string
  readonly scope: McpAccessScope
  readonly group: string
  readonly description: string
  readonly readOnly: boolean
}

export interface McpClientConfigSnippet {
  readonly id: string
  readonly label: string
  readonly format: 'bash' | 'json' | 'toml'
  readonly config: string
  readonly skillPath: string
}

export interface McpSetupResponse {
  readonly companyId: string
  readonly companyName: string
  readonly companySlug: string
  readonly endpointUrl: string
  readonly protocolVersions: readonly string[]
  readonly availableScopes: readonly McpAccessScope[]
  readonly toolCount: number
  readonly tools: readonly McpSetupToolView[]
  readonly skillMd: string
  readonly clientConfigs: readonly McpClientConfigSnippet[]
}

/* --------------------------------------------------------- system status */

export interface SystemStatusResponse {
  readonly ready: boolean
  readonly catalog: {
    readonly ready: boolean
    readonly agentDefs: number
    readonly skills: number
    readonly models: number
    readonly problem?: string
  }
  readonly appliedMigrations: readonly string[]
}

/**
 * Central endpoint path registry. The web client uses these helpers instead of
 * scattering string templates so path changes only need to happen in one place.
 */
export const API_ROUTES = {
  register: '/api/auth/register',
  login: '/api/auth/login',
  logout: '/api/auth/logout',
  me: '/api/auth/me',
  adminUsers: '/api/admin/users',
  approveUser: (id: string) => `/api/admin/users/${encodeURIComponent(id)}/approve`,
  companies: '/api/companies',
  company: (id: string) => `/api/companies/${id}`,
  updateCompany: (id: string) => `/api/companies/${id}`,
  members: (id: string) => `/api/companies/${id}/members`,
  member: (id: string, userId: string) => `/api/companies/${encodeURIComponent(id)}/members/${encodeURIComponent(userId)}`,
  team: (id: string) => `/api/companies/${id}/team`,
  teamMember: (id: string, role: string) => `/api/companies/${id}/team/${role}`,
  knowledge: (id: string) => `/api/companies/${id}/knowledge`,
  knowledgeDoc: (id: string, docId: string) => `/api/companies/${id}/knowledge/${docId}`,
  knowledgeDocContent: (id: string, docId: string) =>
    `/api/companies/${encodeURIComponent(id)}/knowledge/${encodeURIComponent(docId)}/content`,
  knowledgeDocSupersession: (id: string, docId: string) =>
    `/api/companies/${encodeURIComponent(id)}/knowledge/${encodeURIComponent(docId)}/supersession`,
  knowledgeProfile: (id: string) => `/api/companies/${encodeURIComponent(id)}/knowledge/profile`,
  knowledgeProfileDigest: (id: string) =>
    `/api/companies/${encodeURIComponent(id)}/knowledge/profile/digest`,
  knowledgeSearch: (id: string) => `/api/companies/${encodeURIComponent(id)}/knowledge/search`,
  knowledgeReindex: (id: string) => `/api/companies/${id}/knowledge/reindex`,
  knowledgeJobs: (id: string) => `/api/companies/${id}/knowledge/jobs`,
  knowledgeStats: (id: string) => `/api/companies/${id}/knowledge/stats`,
  conversations: (id: string) => `/api/companies/${id}/conversations`,
  conversation: (id: string) => `/api/conversations/${id}`,
  conversationMessages: (id: string) => `/api/conversations/${id}/messages`,
  conversationStream: (id: string) => `/api/conversations/${id}/stream`,
  conversationWorkflow: (id: string) => `/api/conversations/${id}/workflow`,
  conversationPlan: (id: string) => `/api/conversations/${id}/plan`,
  conversationRun: (id: string) => `/api/conversations/${id}/run`,
  conversationReport: (id: string) => `/api/conversations/${id}/report`,
  tasks: (id: string) => `/api/companies/${id}/tasks`,
  task: (taskId: string) => `/api/tasks/${taskId}`,
  taskReview: (taskId: string) => `/api/tasks/${taskId}/review`,
  taskRun: (taskId: string) => `/api/tasks/${taskId}/run`,
  taskRespond: (taskId: string) => `/api/tasks/${taskId}/respond`,
  artifacts: (id: string) => `/api/companies/${id}/artifacts`,
  artifact: (artifactId: string) => `/api/artifacts/${artifactId}`,
  providers: (id: string) => `/api/companies/${id}/providers`,
  provider: (id: string, providerId: string) => `/api/companies/${id}/providers/${providerId}`,
  providerTest: (id: string, providerId: string) => `/api/companies/${id}/providers/${providerId}/test`,
  providerKeys: (id: string, providerId: string) => `/api/companies/${id}/providers/${providerId}/keys`,
  providerKey: (id: string, providerId: string, keyId: string) =>
    `/api/companies/${id}/providers/${providerId}/keys/${keyId}`,
  providerKeyTest: (id: string, providerId: string, keyId: string) =>
    `/api/companies/${id}/providers/${providerId}/keys/${keyId}/test`,
  providerFetchModels: (id: string, providerId: string) =>
    `/api/companies/${id}/providers/${providerId}/fetch-models`,
  providerImportModels: (id: string, providerId: string) =>
    `/api/companies/${id}/providers/${providerId}/import-models`,
  providerPurgeModels: (id: string, providerId: string) =>
    `/api/companies/${id}/providers/${providerId}/purge-models`,
  models: (id: string) => `/api/companies/${id}/models`,
  model: (id: string, modelId: string) => `/api/companies/${id}/models/${modelId}`,
  routes: (id: string) => `/api/companies/${id}/routes`,
  integrations: (id: string) => `/api/companies/${id}/integrations`,
  integration: (id: string, integrationId: string) => `/api/companies/${id}/integrations/${integrationId}`,
  integrationTest: (id: string, integrationId: string) => `/api/companies/${id}/integrations/${integrationId}/test`,
  limits: (id: string) => `/api/companies/${id}/limits`,
  costs: (id: string) => `/api/companies/${id}/costs`,
  runs: (id: string) => `/api/companies/${id}/runs`,
  audit: (id: string) => `/api/companies/${id}/audit`,
  diagram: (id: string) => `/api/companies/${id}/diagram`,
  dashboard: (id: string) => `/api/companies/${id}/dashboard`,
  agencies: '/api/agencies',
  agency: (id: string) => `/api/agencies/${encodeURIComponent(id)}`,
  agencyClients: (id: string) => `/api/agencies/${encodeURIComponent(id)}/clients`,
  campaignLoop: (id: string) => `/api/companies/${encodeURIComponent(id)}/campaign-loop`,
  automationPolicy: (id: string) => `/api/companies/${encodeURIComponent(id)}/automation-policy`,
  campaigns: (id: string) => `/api/companies/${encodeURIComponent(id)}/campaigns`,
  campaign: (companyId: string, campaignId: string) =>
    `/api/companies/${encodeURIComponent(companyId)}/campaigns/${encodeURIComponent(campaignId)}`,
  campaignAction: (companyId: string, campaignId: string, action: 'activate' | 'pause' | 'resume') =>
    `/api/companies/${encodeURIComponent(companyId)}/campaigns/${encodeURIComponent(campaignId)}/${action}`,
  audiences: (id: string) => `/api/companies/${encodeURIComponent(id)}/audiences`,
  audienceContacts: (id: string, audienceId: string) =>
    `/api/companies/${encodeURIComponent(id)}/audiences/${encodeURIComponent(audienceId)}/contacts`,
  audienceImport: (id: string, audienceId: string) =>
    `/api/companies/${encodeURIComponent(id)}/audiences/${encodeURIComponent(audienceId)}/import`,
  jobs: (id: string) => `/api/companies/${encodeURIComponent(id)}/execution-jobs`,
  jobAttempts: (id: string, jobId: string) => `/api/companies/${encodeURIComponent(id)}/execution-jobs/${encodeURIComponent(jobId)}/attempts`,
  metrics: (id: string) => `/api/companies/${encodeURIComponent(id)}/campaign-metrics`,
  mcpTokens: (id: string) => `/api/companies/${encodeURIComponent(id)}/mcp-tokens`,
  mcpTokenRevoke: (id: string, tokenId: string) =>
    `/api/companies/${encodeURIComponent(id)}/mcp-tokens/${encodeURIComponent(tokenId)}/revoke`,
  mcpTokenDelete: (id: string, tokenId: string) =>
    `/api/companies/${encodeURIComponent(id)}/mcp-tokens/${encodeURIComponent(tokenId)}`,
  mcpSetup: (id: string) => `/api/companies/${encodeURIComponent(id)}/mcp/setup`,
  mcpSkillMd: (id: string) => `/api/companies/${encodeURIComponent(id)}/mcp/skill.md`,
  mcpSkillZip: (id: string) => `/api/companies/${encodeURIComponent(id)}/mcp/skill.zip`,
  mcpEndpoint: (id: string) => `/mcp/${encodeURIComponent(id)}`,
  gscStatus: (id: string) => `/api/companies/${encodeURIComponent(id)}/gsc/status`,
  gscServiceAccount: (id: string) => `/api/companies/${encodeURIComponent(id)}/gsc/service-account`,
  gscConnection: (id: string) => `/api/companies/${encodeURIComponent(id)}/gsc/connection`,
  gscDiscover: (id: string) => `/api/companies/${encodeURIComponent(id)}/gsc/properties/discover`,
  gscProperties: (id: string) => `/api/companies/${encodeURIComponent(id)}/gsc/properties`,
  gscProperty: (id: string, pid: string) =>
    `/api/companies/${encodeURIComponent(id)}/gsc/properties/${encodeURIComponent(pid)}`,
  gscSync: (id: string, pid: string) =>
    `/api/companies/${encodeURIComponent(id)}/gsc/properties/${encodeURIComponent(pid)}/sync`,
  gscAnalytics: (id: string, pid: string, rangeDays: number) =>
    `/api/companies/${encodeURIComponent(id)}/gsc/properties/${encodeURIComponent(pid)}/analytics?rangeDays=${rangeDays}`,
  gscInspectUrl: (id: string, pid: string) =>
    `/api/companies/${encodeURIComponent(id)}/gsc/properties/${encodeURIComponent(pid)}/inspect-url`,
  gscExportKb: (id: string, pid: string) =>
    `/api/companies/${encodeURIComponent(id)}/gsc/properties/${encodeURIComponent(pid)}/export-kb`,
  emailInboxStatus: (id: string) => `/api/companies/${encodeURIComponent(id)}/email-inbox/status`,
  emailInboxSync: (id: string) => `/api/companies/${encodeURIComponent(id)}/email-inbox/sync`,
  emailInboxMessages: (id: string) => `/api/companies/${encodeURIComponent(id)}/email-inbox/messages`,
  emailInboxMessage: (id: string, messageId: string) =>
    `/api/companies/${encodeURIComponent(id)}/email-inbox/messages/${encodeURIComponent(messageId)}`,
  emailInboxAnalyze: (id: string, messageId: string) =>
    `/api/companies/${encodeURIComponent(id)}/email-inbox/messages/${encodeURIComponent(messageId)}/analyze`,
  emailInboxReply: (id: string, messageId: string) =>
    `/api/companies/${encodeURIComponent(id)}/email-inbox/messages/${encodeURIComponent(messageId)}/reply`,
  ideas: (id: string) => `/api/companies/${encodeURIComponent(id)}/ideas`,
  idea: (id: string, ideaId: string) =>
    `/api/companies/${encodeURIComponent(id)}/ideas/${encodeURIComponent(ideaId)}`,
  ideasGenerate: (id: string) => `/api/companies/${encodeURIComponent(id)}/ideas/generate`,
  contentProposals: (id: string) => `/api/companies/${encodeURIComponent(id)}/content-proposals`,
  contentProposalApprove: (id: string, proposalId: string) =>
    `/api/companies/${encodeURIComponent(id)}/content-proposals/${encodeURIComponent(proposalId)}/approve`,
  contentProposalReject: (id: string, proposalId: string) =>
    `/api/companies/${encodeURIComponent(id)}/content-proposals/${encodeURIComponent(proposalId)}/reject`,
  contentProposalRollback: (id: string, proposalId: string) =>
    `/api/companies/${encodeURIComponent(id)}/content-proposals/${encodeURIComponent(proposalId)}/rollback`,
  systemStatus: '/api/system/status',
  health: '/healthz',
  ready: '/readyz',
} as const

export type {
  OfficeOverviewResponse,
  OfficeAgentDeskResponse,
  OfficeDispatchTaskResponse,
  OfficeTasksResponse,
  OfficeDeskPingResponse,
} from './office.ts'
