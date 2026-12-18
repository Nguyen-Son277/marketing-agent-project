import { z } from 'zod'
import { AGENT_ROLES, AGENT_MESSAGE_KINDS, type AgentRole, type ModelTier, type TaskStatus } from './domain.ts'
import type { TaskView } from './api.ts'
import type { WorkflowActiveRun } from './workflow.ts'
import type { AgentPresetRecord, ArtifactRecord, AgentMessageRecord, KbAclRecord } from './types.ts'


/** Metadata for a single department room on the isometric 3D office campus. */
export interface OfficeRoom {
  readonly id: string
  readonly role: AgentRole
  /** Legacy alias retained for existing consumers; always equals role. */
  readonly department: string
  readonly nameVi: string
  readonly nameEn: string
  readonly descriptionVi: string
  readonly descriptionEn: string
  readonly themeColor: string // Distinct pastel accent color for the department
  readonly gridX: number
  readonly gridY: number
  readonly width: number
  readonly height: number
}

/** The 11 department rooms corresponding to the 11 agents on the 3D AI office campus. */
export const OFFICE_ROOMS: readonly OfficeRoom[] = [
  {
    id: 'marketing-leader',
    role: 'marketing-leader',
    department: 'marketing-leader',
    nameVi: 'Phòng Điều hành & Lãnh đạo',
    nameEn: 'Executive Suite',
    descriptionVi: 'Điều hành chiến lược, phân bổ công việc và kiểm soát chất lượng.',
    descriptionEn: 'Leads strategy, task allocation, and quality control.',
    themeColor: '#E0AAFF',
    gridX: 500,
    gridY: 100,
    width: 320,
    height: 220,
  },
  {
    id: 'market-research',
    role: 'market-research',
    department: 'market-research',
    nameVi: 'Viện Nghiên cứu Thị trường',
    nameEn: 'Market Intel Lab',
    descriptionVi: 'Nghiên cứu thị trường, khách hàng và đối thủ cạnh tranh.',
    descriptionEn: 'Researches markets, customers, and competitors.',
    themeColor: '#A8DADC',
    gridX: 150,
    gridY: 120,
    width: 280,
    height: 200,
  },
  {
    id: 'content-writer',
    role: 'content-writer',
    department: 'content-writer',
    nameVi: 'Xưởng Sáng tạo Nội dung',
    nameEn: 'Content Hub',
    descriptionVi: 'Lên ý tưởng và sản xuất nội dung đa kênh.',
    descriptionEn: 'Plans and produces multi-channel content.',
    themeColor: '#FFD166',
    gridX: 850,
    gridY: 120,
    width: 280,
    height: 200,
  },
  {
    id: 'seo-technical',
    role: 'seo-technical',
    department: 'seo-technical',
    nameVi: 'Trạm Kỹ thuật SEO & Web',
    nameEn: 'SEO & Technical Pod',
    descriptionVi: 'Tối ưu SEO kỹ thuật, website và khả năng hiển thị tìm kiếm.',
    descriptionEn: 'Optimizes technical SEO, websites, and search visibility.',
    themeColor: '#06D6A0',
    gridX: 120,
    gridY: 360,
    width: 280,
    height: 200,
  },
  {
    id: 'web-technical',
    role: 'web-technical',
    department: 'web-technical',
    nameVi: 'Phòng Kỹ thuật Web & IT',
    nameEn: 'Web & IT Pod',
    descriptionVi: 'Quản trị website, sửa nội dung web, triển khai kỹ thuật và mã tracking.',
    descriptionEn: 'Manages websites, updates web content, deploys tracking and tech tasks.',
    themeColor: '#0EA5E9',
    gridX: 500,
    gridY: 640,
    width: 320,
    height: 200,
  },
  {
    id: 'social-media',
    role: 'social-media',
    department: 'social-media',
    nameVi: 'Studio Mạng xã hội',
    nameEn: 'Social Media Studio',
    descriptionVi: 'Lập kế hoạch và quản lý hoạt động trên mạng xã hội.',
    descriptionEn: 'Plans and manages social media activity.',
    themeColor: '#FF9EAA',
    gridX: 880,
    gridY: 360,
    width: 280,
    height: 200,
  },
  {
    id: 'paid-media',
    role: 'paid-media',
    department: 'paid-media',
    nameVi: 'Phòng Chiến dịch Ads',
    nameEn: 'Paid Ads War Room',
    descriptionVi: 'Thiết lập, tối ưu và theo dõi các chiến dịch quảng cáo trả phí.',
    descriptionEn: 'Launches, optimizes, and monitors paid advertising campaigns.',
    themeColor: '#F77F00',
    gridX: 500,
    gridY: 400,
    width: 320,
    height: 200,
  },
  {
    id: 'email-crm',
    role: 'email-crm',
    department: 'email-crm',
    nameVi: 'Trạm Chăm sóc & CRM',
    nameEn: 'CRM & Retention Lounge',
    descriptionVi: 'Nuôi dưỡng khách hàng tiềm năng và tăng khả năng giữ chân.',
    descriptionEn: 'Nurtures leads and improves customer retention.',
    themeColor: '#90E0EF',
    gridX: 150,
    gridY: 600,
    width: 280,
    height: 200,
  },
  {
    id: 'design-video',
    role: 'design-video',
    department: 'design-video',
    nameVi: 'Studio Thiết kế & Video',
    nameEn: 'Design & Motion Hub',
    descriptionVi: 'Tạo thiết kế hình ảnh, video và nội dung chuyển động.',
    descriptionEn: 'Creates visual design, video, and motion content.',
    themeColor: '#DDA15E',
    gridX: 850,
    gridY: 600,
    width: 280,
    height: 200,
  },
  {
    id: 'analytics',
    role: 'analytics',
    department: 'analytics',
    nameVi: 'Trung tâm Dữ liệu & Báo cáo',
    nameEn: 'Data Analytics Center',
    descriptionVi: 'Phân tích hiệu suất và xây dựng báo cáo marketing.',
    descriptionEn: 'Analyzes performance and builds marketing reports.',
    themeColor: '#B5E48C',
    gridX: 800,
    gridY: 820,
    width: 280,
    height: 200,
  },
  {
    id: 'community-care',
    role: 'community-care',
    department: 'community-care',
    nameVi: 'Trạm Hỗ trợ Cộng đồng',
    nameEn: 'Community Care Pod',
    descriptionVi: 'Hỗ trợ cộng đồng và phản hồi tương tác của khách hàng.',
    descriptionEn: 'Supports the community and responds to customer engagement.',
    themeColor: '#F8B4D9',
    gridX: 200,
    gridY: 820,
    width: 280,
    height: 200,
  },
]

export type OfficeFurnitureType =
  | 'desk' | 'chair' | 'dual_monitors' | 'laptop' | 'desk_lamp' | 'plant'
  | 'whiteboard' | 'server_rack' | 'bookshelf' | 'coffee_machine' | 'sofa'
  | 'ring_light' | 'drawing_tablet'

export interface OfficeFurnitureItem {
  readonly id: string
  readonly type: OfficeFurnitureType
  readonly labelVi: string
  readonly labelEn: string
  readonly relX: number
  readonly relY: number
  readonly scale?: number
  readonly rotation?: number
}

export interface OfficeWorkstation {
  readonly deskType: string
  readonly chairType: string
  readonly equipment: readonly string[]
  readonly decor?: readonly string[]
  readonly decorations?: readonly string[]
}

export type AgentOfficeStatus = 'idle' | 'working' | 'reviewing' | 'blocked' | 'done' | 'offline'

/** Stable personal identities, independent of localized department labels. */
export const OFFICE_PERSONA_NAMES: Readonly<Record<AgentRole, string>> = {
  'marketing-leader': 'Minh',
  'market-research': 'Linh',
  'content-writer': 'An',
  'seo-technical': 'Khoa',
  'web-technical': 'Nam',
  'social-media': 'Vy',
  'paid-media': 'Quân',
  'email-crm': 'Mai',
  'design-video': 'Duy',
  analytics: 'Huy',
  'community-care': 'Nhi',
}

/** Metadata only: never expose message bodies in office overview or live events. */
export const officeInteractionSchema = z.object({
  messageId: z.string().min(1),
  createdAt: z.string().datetime({ offset: true }),
  from: z.enum(AGENT_ROLES),
  to: z.enum(AGENT_ROLES),
  kind: z.enum(AGENT_MESSAGE_KINDS),
  taskId: z.string().min(1).nullable(),
  taskTitle: z.string().nullable().optional(),
  taskStatus: z.string().nullable().optional(),
  replyToMessageId: z.string().min(1).optional(),
})

export interface OfficeInteraction {
  readonly messageId: string
  readonly createdAt: string
  /** Canonical role keys (never agent definition IDs or display names). */
  readonly from: string
  readonly to: string
  readonly kind: 'request' | 'reply' | 'handoff' | 'blocker'
  readonly taskId: string | null
  readonly taskTitle?: string | null
  readonly taskStatus?: string | null
  readonly replyToMessageId?: string
}

/** Shared runtime validation for the metadata-only agent.message event payload. */
export const agentMessageEventPayloadSchema = officeInteractionSchema.extend({
  conversationId: z.string().min(1).optional(),
})
export interface AgentMessageEventPayload extends OfficeInteraction {
  readonly conversationId?: string
}

/** Real-time visual state of an individual agent on the office campus. */
export interface AgentOfficeState {
  readonly agentDefId: string
  readonly role: AgentRole
  readonly department: string
  readonly name: string
  readonly displayName: string
  readonly personaName: string
  readonly isLeader: boolean
  readonly enabled: boolean
  readonly tier: ModelTier
  readonly modelLabel: string | null
  readonly status: AgentOfficeStatus
  readonly activityState?: 'typing' | 'reading' | 'inspecting' | 'calling' | 'relaxing' | 'idle' | 'offline'
  readonly screenMode?: 'active' | 'idle' | 'error' | 'off'
  readonly currentTaskId: string | null
  readonly currentTaskTitle: string | null
  /** Unstarted planned (`assigned`) task waiting for the user to run the plan. */
  readonly queuedTaskId?: string | null
  readonly queuedTaskTitle?: string | null
  readonly currentActionVi: string
  readonly currentActionEn: string
  readonly deskPosition: { readonly x: number; readonly y: number; readonly z: number }
  readonly workstation?: OfficeWorkstation
  readonly room?: OfficeRoom
  readonly preset?: unknown
  readonly today?: { readonly tokens: number; readonly costUsd: number; readonly completedTasks: number }
  readonly stats: {
    readonly tasksCompletedToday: number
    readonly tokensUsedToday: number
    readonly costUsdToday: number
  }
  /** Tools actively executing right now in a live run (empty when idle). */
  readonly activeTools?: readonly string[]
  /** Static tools granted in this agent's preset configuration. */
  readonly configuredTools?: readonly string[]
}

/** Aggregate activity statistics across the AI office campus. */
export interface OfficeCampusStats {
  readonly totalAgents: number
  readonly activeAgents?: number
  readonly enabledAgents?: number
  readonly busyAgents?: number
  readonly workingAgents?: number
  readonly tasksToday?: number
  readonly tasksCompletedToday?: number
  readonly costUsdToday?: number
  readonly totalCostTodayUsd?: number
}

/** Overview payload for the AI office campus. */
export interface OfficeOverviewResponse {
  readonly campus: {
    readonly width: number
    readonly height: number
    readonly rooms: readonly OfficeRoom[]
  }
  readonly rooms: readonly OfficeRoom[]
  readonly agents: readonly AgentOfficeState[]
  readonly stats: OfficeCampusStats
  readonly recentTasks?: readonly unknown[]
  readonly recentInteractions: readonly OfficeInteraction[]
  readonly activeRuns?: readonly WorkflowActiveRun[]
}

/** Summary of a recent task assigned to an agent, surfaced inside the Desk modal. */
export interface OfficeAgentTaskSummary {
  readonly id: string
  readonly title: string
  readonly status: TaskStatus | string
  readonly deliverableSpec: string | null
  readonly hasResult: boolean
  readonly resultPreview: string | null
  readonly updatedAt: string
}

/** Detailed desk inspection payload for a single agent. */
export interface OfficeAgentDeskResponse {
  readonly agent: AgentOfficeState & { readonly id: string }
  readonly workstation: OfficeWorkstation
  readonly preset: AgentPresetRecord | null
  /** Compatibility fields retained for existing API consumers. */
  readonly knowledgeAccess: readonly KbAclRecord[]
  readonly artifacts: readonly ArtifactRecord[]
  readonly messages: readonly AgentMessageRecord[]
  readonly skills: readonly { readonly name: string; readonly description: string; readonly category: string }[]
  readonly tools: readonly string[]
  readonly knowledge: readonly { readonly category: string; readonly canRead: boolean; readonly canWrite: boolean }[]
  readonly recentTasks?: readonly OfficeAgentTaskSummary[]
  readonly recentArtifacts: readonly {
    readonly id: string
    readonly taskId: string | null
    readonly name: string
    readonly kind: string
    readonly contentPreview?: string | null
    readonly createdAt: string
  }[]
  readonly recentMessages: readonly {
    readonly id: string
    readonly taskId?: string | null
    readonly taskTitle?: string | null
    readonly taskStatus?: string | null
    readonly kind?: string
    readonly fromAgent: string
    readonly toAgent: string
    readonly contentMd: string
    readonly createdAt: string
  }[]
}

/** Input payload for dispatching a quick task from the office view. */
export interface OfficeDispatchTaskInput {
  readonly assigneeRole: AgentRole
  readonly title: string
  readonly briefMd: string
  readonly priority?: number
  readonly deadline?: string
}

/** Response returned after dispatching a quick task. */
export interface OfficeDispatchTaskResponse {
  readonly task: TaskView
  readonly agentState: AgentOfficeState
}

/** List of tasks scoped to the office view. */
export interface OfficeTasksResponse {
  readonly tasks: readonly TaskView[]
  readonly counts: Readonly<Record<TaskStatus, number>>
}

/** Response returned when pinging an agent's desk. */
export interface OfficeDeskPingResponse {
  readonly ok: boolean
  readonly role: AgentRole
  readonly message: string
  readonly timestamp: string
}

/** Server-Sent Event emitted on the live office stream. */
export interface OfficeStreamEvent {
  readonly type: string
  readonly companyId: string
  readonly at: string
  readonly payload: unknown
}

/* ------------------------------------------------------------- Zod schemas */

export const officeDispatchSchema = z.object({
  assigneeRole: z.string().min(1),
  title: z.string().min(1).max(200),
  briefMd: z.string().min(1).max(10000),
  priority: z.coerce.number().int().min(1).max(10).optional().default(5),
  deadline: z.string().optional(),
})

export const officeFilterSchema = z.object({
  role: z.string().optional(),
  status: z.string().optional(),
})

export const officeDeskPingSchema = z.object({
  message: z.string().max(500).optional(),
})
