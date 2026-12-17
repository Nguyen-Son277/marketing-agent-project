/**
 * Shared domain constants and API contracts for Brainstorm chat mode
 * and the Growth Ideas Hub (`/y-tuong`).
 */

export const CHAT_MODES = ['campaign', 'brainstorm'] as const
export type ChatMode = (typeof CHAT_MODES)[number]

export const IDEA_CATEGORIES = ['content', 'product_offer', 'growth_channel'] as const
export type IdeaCategory = (typeof IDEA_CATEGORIES)[number]

export const IDEA_STATUSES = ['new', 'approved', 'in_progress', 'done', 'archived'] as const
export type IdeaStatus = (typeof IDEA_STATUSES)[number]

export const IDEA_LEVELS = ['high', 'medium', 'low'] as const
export type IdeaLevel = (typeof IDEA_LEVELS)[number]

export interface GrowthIdeaView {
  readonly id: string
  readonly companyId: string
  readonly title: string
  readonly category: IdeaCategory
  readonly status: IdeaStatus
  readonly summary: string
  readonly rationale: string
  readonly evidenceSources: readonly string[]
  readonly impact: IdeaLevel
  readonly effort: IdeaLevel
  readonly targetAudience: string | null
  readonly firstStep: string | null
  readonly suggestedBrief: string | null
  readonly generatedByRole: string | null
  readonly sourceConvId: string | null
  readonly createdByUserId: string | null
  readonly createdAt: string
  readonly updatedAt: string
}

export interface IdeaCategoryCounts {
  readonly content: number
  readonly productOffer: number
  readonly growthChannel: number
}

export interface IdeaStatusCounts {
  readonly new: number
  readonly approved: number
  readonly inProgress: number
  readonly done: number
  readonly archived: number
}

export interface IdeaCountsSummary {
  readonly total: number
  readonly byCategory: IdeaCategoryCounts
  readonly byStatus: IdeaStatusCounts
}

export interface GrowthIdeasListResponse {
  readonly items: readonly GrowthIdeaView[]
  readonly total: number
  readonly counts: IdeaCountsSummary
}

export interface CreateIdeaBody {
  readonly title: string
  readonly category: IdeaCategory
  readonly status?: IdeaStatus
  readonly summary?: string
  readonly rationale?: string
  readonly evidenceSources?: readonly string[]
  readonly impact?: IdeaLevel
  readonly effort?: IdeaLevel
  readonly targetAudience?: string | null
  readonly firstStep?: string | null
  readonly suggestedBrief?: string | null
  readonly generatedByRole?: string | null
  readonly sourceConvId?: string | null
}

export interface UpdateIdeaBody {
  readonly title?: string
  readonly category?: IdeaCategory
  readonly status?: IdeaStatus
  readonly summary?: string
  readonly rationale?: string
  readonly evidenceSources?: readonly string[]
  readonly impact?: IdeaLevel
  readonly effort?: IdeaLevel
  readonly targetAudience?: string | null
  readonly firstStep?: string | null
  readonly suggestedBrief?: string | null
}

export interface GenerateIdeasBody {
  readonly focus?: string
  readonly category?: 'all' | IdeaCategory
  readonly count?: number
}

export interface GenerateIdeasResponse {
  readonly ideas: readonly GrowthIdeaView[]
  readonly count: number
  readonly agentRole: string
  readonly costUsd: number
}
