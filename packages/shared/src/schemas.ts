/** Zod validators for HTTP and tool boundaries. Records use snake-free camelCase. */
import { z } from 'zod'
import { validation } from './errors.ts'
import {
  AGENT_ROLES,
  ARTIFACT_KINDS,
  COMPANY_ROLES,
  INTEGRATION_KINDS,
  KB_CATEGORY_CODES,
  MODEL_TIERS,
  PROVIDER_KINDS,
  AGENCY_ROLES,
  CAMPAIGN_CHANNELS,
  CAMPAIGN_STATUSES,
  CAMPAIGN_ITEM_STATUSES,
  CONSENT_STATUSES,
} from './domain.ts'

export const emailSchema = z.string().trim().toLowerCase().email('Email không hợp lệ')
export const passwordSchema = z
  .string()
  .min(10, 'Mật khẩu cần ít nhất 10 ký tự')
  .max(200, 'Mật khẩu quá dài')

export const registerSchema = z.object({
  email: emailSchema,
  password: passwordSchema,
  name: z.string().trim().min(1, 'Cần tên hiển thị').max(120),
})
export type RegisterInput = z.infer<typeof registerSchema>

export const loginSchema = z.object({
  email: emailSchema,
  password: z.string().min(1, 'Cần mật khẩu').max(200),
})
export type LoginInput = z.infer<typeof loginSchema>

export const createCompanySchema = z.object({
  name: z.string().trim().min(1, 'Cần tên công ty').max(160),
})
export type CreateCompanyInput = z.infer<typeof createCompanySchema>

export const providerKindSchema = z.enum(PROVIDER_KINDS)
export const providerKeyUsageModeSchema = z.enum(['failover', 'round_robin'])
export const modelTierSchema = z.enum(MODEL_TIERS)
export const agentRoleSchema = z.enum(AGENT_ROLES)
export const companyRoleSchema = z.enum(COMPANY_ROLES)
export const artifactKindSchema = z.enum(ARTIFACT_KINDS)
export const integrationKindSchema = z.enum(INTEGRATION_KINDS)
export const kbCategorySchema = z.enum(KB_CATEGORY_CODES as [string, ...string[]])

export const createProviderSchema = z.object({
  name: z.string().trim().min(1).max(80),
  kind: providerKindSchema.default('openai_compatible'),
  baseUrl: z.string().trim().url('URL không hợp lệ'),
  keyUsageMode: providerKeyUsageModeSchema.default('failover'),
  /**
   * Optional initial API key. Plaintext is accepted once on creation and encrypted
   * immediately. Add subsequent keys via `/providers/:id/keys`.
   */
  apiKey: z.string().trim().min(1).max(500).optional(),
  apiKeyLabel: z.string().trim().min(1).max(80).optional(),
  extraJson: z.record(z.unknown()).optional(),
  enabled: z.boolean().default(true),
})
export type CreateProviderInput = z.infer<typeof createProviderSchema>

/**
 * Updating a provider intentionally excludes API keys: key rotation happens per
 * key so a typo cannot silently overwrite a live key and multiple keys can coexist.
 */
export const updateProviderSchema = z.object({
  name: z.string().trim().min(1).max(80).optional(),
  kind: providerKindSchema.optional(),
  baseUrl: z.string().trim().url('URL không hợp lệ').optional(),
  keyUsageMode: providerKeyUsageModeSchema.optional(),
  extraJson: z.record(z.unknown()).optional(),
  enabled: z.boolean().optional(),
})
export type UpdateProviderInput = z.infer<typeof updateProviderSchema>

export const createProviderKeySchema = z.object({
  label: z.string().trim().min(1, 'Cần nhãn cho khoá').max(80),
  apiKey: z.string().trim().min(1).max(500),
  /** Lower numbers run first. Use 100 for the primary key and 200, 300, ... for fallbacks. */
  priority: z.number().int().min(0).max(10_000).default(100),
  enabled: z.boolean().default(true),
})
export type CreateProviderKeyInput = z.infer<typeof createProviderKeySchema>

export const updateProviderKeySchema = createProviderKeySchema.partial()
export type UpdateProviderKeyInput = z.infer<typeof updateProviderKeySchema>

/** Model fetch options: pick a specific key ID, or omit to use the highest-priority enabled key. */
export const fetchModelsSchema = z.object({
  keyId: z.string().min(1).optional(),
})
export type FetchModelsInput = z.infer<typeof fetchModelsSchema>

export const importModelSchema = z.object({
  modelId: z.string().trim().min(1).max(200),
  label: z.string().trim().min(1).max(160).optional(),
  contextWindow: z.number().int().positive().max(10_000_000).optional(),
  maxOutput: z.number().int().positive().max(1_000_000).optional(),
  supportsTools: z.boolean().optional(),
  supportsVision: z.boolean().optional(),
  costInPerMtok: z.number().min(0).optional(),
  costOutPerMtok: z.number().min(0).optional(),
})
export type ImportModelInput = z.infer<typeof importModelSchema>

export const importModelsSchema = z.object({
  models: z.array(importModelSchema).min(1).max(200),
})
export type ImportModelsInput = z.infer<typeof importModelsSchema>

export const createModelSchema = z.object({
  providerId: z.string().min(1),
  modelId: z.string().trim().min(1).max(200),
  label: z.string().trim().min(1).max(160),
  contextWindow: z.number().int().positive().max(10_000_000).default(128_000),
  maxOutput: z.number().int().positive().max(1_000_000).default(16_000),
  supportsTools: z.boolean().default(true),
  supportsVision: z.boolean().default(false),
  costInPerMtok: z.number().finite().min(0).default(0),
  costOutPerMtok: z.number().finite().min(0).default(0),
  enabled: z.boolean().default(true),
})
export type CreateModelInput = z.infer<typeof createModelSchema>

export const updateModelSchema = createModelSchema.partial().omit({ providerId: true })
export type UpdateModelInput = z.infer<typeof updateModelSchema>

export const upsertRouteSchema = z.object({
  agentRole: agentRoleSchema,
  tier: modelTierSchema,
  modelFk: z.string().min(1),
  reasoningEffort: z.string().trim().max(40).nullable().optional(),
  maxTokens: z.number().int().positive().nullable().optional(),
  priority: z.number().int().min(0).max(100).default(100),
})
export type UpsertRouteInput = z.infer<typeof upsertRouteSchema>

export const updateTeamMemberSchema = z.object({
  enabled: z.boolean().optional(),
  displayName: z.string().trim().max(120).nullable().optional(),
  modelFk: z.string().min(1).nullable().optional(),
  /**
   * Ordered list of fallback models. Capped at 5 so retry chains stay bounded —
   * each entry triggers a real LLM call with latency and token cost.
   */
  fallbackModelFks: z.array(z.string().min(1)).max(5).optional(),
  tier: modelTierSchema.optional(),
  reasoningEffort: z.string().trim().max(40).nullable().optional(),
  maxTokens: z.number().int().positive().max(1_000_000).nullable().optional(),
  contextBudgetTokens: z.number().int().min(2_000).max(2_000_000).optional(),
  systemPromptOverride: z.string().max(20_000).nullable().optional(),
  requireApproval: z.boolean().optional(),
  skills: z.array(z.string().trim().min(1)).optional(),
  tools: z.array(z.string().trim().min(1)).optional(),
  knowledge: z
    .array(
      z.object({
        category: kbCategorySchema,
        canRead: z.boolean().default(true),
        canWrite: z.boolean().default(false),
      }),
    )
    .optional(),
})
export type UpdateTeamMemberInput = z.infer<typeof updateTeamMemberSchema>

/**
 * Rename a company.
 *
 * Capped at 120 characters so the name fits the header and company switcher;
 * trimmed so whitespace-only values are rejected.
 */
export const updateCompanySchema = z.object({
  name: z.string().trim().min(1, 'Cần tên công ty').max(120, 'Tên công ty quá dài'),
})

export const createConversationSchema = z.object({
  title: z.string().trim().min(1).max(200).default('Cuộc trao đổi mới'),
  /**
   * Language agents use to respond in this conversation.
   *
   * Unknown values are rejected rather than silently coerced to `'vi'` so callers
   * get an immediate error instead of discovering the wrong language in a report.
   * Allowed codes are declared inline because `shared` cannot depend on `i18n`.
   */
  language: z.enum(['vi', 'en']).default('vi'),
})
export type CreateConversationInput = z.infer<typeof createConversationSchema>

export const updateConversationSchema = z.object({
  title: z.string().trim().min(1, 'Cần có tên cuộc trao đổi').max(200, 'Tên cuộc trao đổi quá dài'),
})
export type UpdateConversationInput = z.infer<typeof updateConversationSchema>

export const deleteConversationSchema = z.object({
  deleteTasks: z.boolean().default(false),
})
export type DeleteConversationInput = z.infer<typeof deleteConversationSchema>

export const sendMessageSchema = z.object({
  mode: z.literal('campaign').default('campaign'),
  content: z.string().trim().max(20_000).default(''),
  attachmentIds: z.array(z.string().uuid()).max(5).default([]),
  /** When true the leader plans and dispatches immediately instead of asking first. */
  autoPlan: z.boolean().default(false),
  /**
   * Structured answers to the clarification card if the Leader asked questions on
   * the previous turn.
   *
   * Option IDs are sent alongside `content` so the server can map answers
   * deterministically onto brief fields instead of inferring intent from prose
   * (e.g. mistaking "Do not run TikTok" for running TikTok).
   */
  answers: z
    .array(
      z.object({
        field: z.string().trim().min(1).max(40),
        optionIds: z.array(z.string().trim().min(1).max(80)).max(20).default([]),
        custom: z.string().trim().max(2_000).optional(),
      }),
    )
    .max(6)
    .default([]),
}).refine((input) => input.content.length > 0 || input.attachmentIds.length > 0, {
  message: 'Cần nội dung hoặc tệp đính kèm', path: ['content'],
}).refine((input) => new Set(input.attachmentIds).size === input.attachmentIds.length, {
  message: 'Tệp đính kèm bị trùng', path: ['attachmentIds'],
})
export type SendMessageInput = z.infer<typeof sendMessageSchema>

export const upsertKnowledgeSchema = z.object({
  path: z.string().trim().min(1).max(400),
  title: z.string().trim().min(1).max(300),
  category: kbCategorySchema,
  tags: z.array(z.string().trim().min(1).max(60)).max(30).default([]),
  content: z.string().max(2_000_000),
})
export type UpsertKnowledgeInput = z.infer<typeof upsertKnowledgeSchema>

export const reindexSchema = z.object({
  paths: z.array(z.string().trim().min(1)).max(500).optional(),
  force: z.boolean().default(false),
})
export type ReindexInput = z.infer<typeof reindexSchema>

export const reviewTaskSchema = z.object({
  decision: z.enum(['approve', 'request_changes', 'cancel']),
  note: z.string().trim().max(4_000).optional(),
})
export type ReviewTaskInput = z.infer<typeof reviewTaskSchema>

/** Firecrawl Cloud only requires an API key; custom baseUrl is optional for self-hosted/proxy setups. */
export const firecrawlConfigSchema = z.object({
  apiKey: z.string().trim().min(1, 'Cần API key Firecrawl').max(2000),
  baseUrl: z.string().trim().url('URL Firecrawl không hợp lệ').refine((value) => {
    try {
      const url = new URL(value)
      return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password && !url.search && !url.hash
    } catch { return false }
  }, 'URL phải là HTTP/HTTPS, không chứa thông tin đăng nhập, query hoặc fragment').optional(),
}).strict()

/** SMTP credentials are entered field-by-field in Settings; arbitrary JSON is not accepted. */
export const smtpConfigSchema = z.object({
  host: z.string().trim().min(1, 'Cần máy chủ SMTP').max(255),
  port: z.coerce.number().int().min(1).max(65_535),
  user: z.string().trim().min(1, 'Cần tài khoản SMTP').max(320),
  password: z.string().min(1, 'Cần mật khẩu SMTP').max(2_000),
  from: z.string().trim().min(1, 'Cần địa chỉ gửi').max(320),
}).strict()

/** IMAP credentials are entered field-by-field in Settings; arbitrary JSON is not accepted. */
export const imapConfigSchema = z.object({
  host: z.string().trim().min(1, 'Cần máy chủ IMAP').max(255),
  port: z.coerce.number().int().min(1).max(65_535).default(993),
  user: z.string().trim().min(1, 'Cần tài khoản IMAP').max(320),
  password: z.string().min(1, 'Cần mật khẩu IMAP').max(2_000),
  folder: z.string().trim().min(1, 'Cần tên thư mục IMAP').max(120).default('INBOX'),
  secure: z.boolean().default(true),
  pollIntervalMinutes: z.coerce.number().int().min(0).max(60).default(5),
}).strict()

export const upsertIntegrationSchema = z.object({
  kind: integrationKindSchema,
  name: z.string().trim().min(1).max(80),
  /** Integration secrets/credentials, encrypted before storage. */
  config: z.record(z.unknown()),
}).superRefine((input, ctx) => {
  if (input.kind !== 'firecrawl' && input.kind !== 'email-smtp' && input.kind !== 'email-imap') return
  const schema =
    input.kind === 'firecrawl'
      ? firecrawlConfigSchema
      : input.kind === 'email-smtp'
        ? smtpConfigSchema
        : imapConfigSchema
  const result = schema.safeParse(input.config)
  if (!result.success) {
    for (const issue of result.error.issues) ctx.addIssue({ ...issue, path: ['config', ...issue.path] })
  }
}).transform((input) => input.kind === 'firecrawl'
  ? { ...input, config: firecrawlConfigSchema.parse(input.config) }
  : input.kind === 'email-smtp'
    ? { ...input, config: smtpConfigSchema.parse(input.config) }
    : input.kind === 'email-imap'
      ? { ...input, config: imapConfigSchema.parse(input.config) }
      : input)
export type UpsertIntegrationInput = z.infer<typeof upsertIntegrationSchema>

export const costQuerySchema = z.object({
  from: z.string().datetime().optional(),
  to: z.string().datetime().optional(),
})
export type CostQueryInput = z.infer<typeof costQuerySchema>

export const paginationSchema = z.object({
  limit: z.coerce.number().int().min(1).max(200).default(50),
  offset: z.coerce.number().int().min(0).default(0),
})
export type PaginationInput = z.infer<typeof paginationSchema>

/* ---------------------------------------------------------- CampaignLoop */

export const agencyRoleSchema = z.enum(AGENCY_ROLES)
export const campaignChannelSchema = z.enum(CAMPAIGN_CHANNELS)
export const campaignStatusSchema = z.enum(CAMPAIGN_STATUSES)
export const campaignItemStatusSchema = z.enum(CAMPAIGN_ITEM_STATUSES)
export const consentStatusSchema = z.enum(CONSENT_STATUSES)

export const createAgencySchema = z.object({
  name: z.string().trim().min(1, 'Cần tên agency').max(160),
})
export type CreateAgencyInput = z.infer<typeof createAgencySchema>

export const addAgencyMemberSchema = z.object({
  email: emailSchema,
  role: agencyRoleSchema.default('operator'),
})
export type AddAgencyMemberInput = z.infer<typeof addAgencyMemberSchema>

export const createCampaignSchema = z.object({
  name: z.string().trim().min(1, 'Cần tên chiến dịch').max(200),
  timezone: z.string().trim().min(1).max(80).default('Asia/Ho_Chi_Minh'),
  objective: z.string().trim().max(2_000).nullable().optional(),
  items: z.array(z.object({
    channel: campaignChannelSchema,
    title: z.string().trim().min(1).max(240),
    content: z.string().trim().min(1).max(50_000),
    link: z.string().url().nullable().optional(),
    audienceId: z.string().trim().min(1).nullable().optional(),
    scheduledAt: z.string().datetime().nullable().optional(),
  })).min(1, 'Cần ít nhất một nội dung').max(500),
})
export type CreateCampaignInput = z.infer<typeof createCampaignSchema>

export const updateAutomationPolicySchema = z.object({
  enabled: z.boolean().optional(),
  timezone: z.string().trim().min(1).max(80).optional(),
  channels: z.array(campaignChannelSchema).max(3).optional(),
  maxPostsPerDay: z.number().int().min(0).max(10_000).optional(),
  maxEmailsPerDay: z.number().int().min(0).max(1_000_000).optional(),
  allowedHosts: z.array(z.string().trim().min(1).max(255)).max(50).optional(),
  quietStart: z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/).nullable().optional(),
  quietEnd: z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/).nullable().optional(),
  killSwitch: z.boolean().optional(),
})
export type UpdateAutomationPolicyInput = z.infer<typeof updateAutomationPolicySchema>

export const createAudienceSchema = z.object({
  name: z.string().trim().min(1, 'Cần tên danh sách').max(160),
})
export type CreateAudienceInput = z.infer<typeof createAudienceSchema>

export const importAudienceContactSchema = z.object({
  email: emailSchema,
  name: z.string().trim().max(160).nullable().optional(),
  source: z.string().trim().min(1).max(200),
  consentAt: z.string().datetime(),
  consentVersion: z.string().trim().min(1).max(120),
})
export const importAudienceSchema = z.object({
  contacts: z.array(importAudienceContactSchema).min(1).max(100_000),
})
export type ImportAudienceInput = z.infer<typeof importAudienceSchema>

export const addCampaignItemSchema = z.object({
  channel: campaignChannelSchema,
  title: z.string().trim().min(1).max(240),
  content: z.string().trim().min(1).max(50_000),
  link: z.string().url().nullable().optional(),
  audienceId: z.string().trim().min(1).nullable().optional(),
  scheduledAt: z.string().datetime().nullable().optional(),
})
export type AddCampaignItemInput = z.infer<typeof addCampaignItemSchema>

/** Parse a payload or throw a 400-shaped validation AppError. */
export function parseOrThrow<S extends z.ZodTypeAny>(schema: S, payload: unknown, label = 'dữ liệu'): z.output<S> {
  const result = schema.safeParse(payload)
  if (!result.success) {
    const issues = result.error.issues.map((i) => ({
      path: i.path.join('.') || '(root)',
      message: i.message,
    }))
    throw validation(`${label} không hợp lệ`, issues)
  }
  return result.data
}

export { officeDispatchSchema, officeFilterSchema, officeDeskPingSchema } from './office.ts'

