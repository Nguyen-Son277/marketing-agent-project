/**
 * Agent Team configuration screen — manage each agent's enabled state, primary
 * and fallback models, tier, assigned skills, tools, and knowledge permissions.
 *
 * Also surfaces configuration warnings (missing skills, unreadable knowledge
 * categories, or missing primary models) right next to the save controls.
 */
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type { DiagramNode, DiagramResponse, ModelTier, TeamMemberView, TeamResponse } from '@marketing-agent/shared'
import { KB_CATEGORIES, MODEL_TIERS } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import type { RouteId } from '../Shell.tsx'
import { QuickModelConfigDialog } from '../components/QuickModelConfigDialog.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  LoadingSpinner,
  PageContainer,
  PageHeader,
  SelectInput,
  StatCard,
} from '../components/ui.tsx'

/** Translation keys for model tiers so switching locale updates dropdowns automatically. */
const TIER_LABEL_KEY: Readonly<Record<ModelTier, MessageKey>> = {
  light: 'modelTier.light',
  standard: 'modelTier.standard',
  deep: 'modelTier.deep',
}

/** Explicit map from standard KB category codes to typed translation keys. */
const CATEGORY_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  '00-cong-ty': 'kbCategory.00-cong-ty',
  '10-brand': 'kbCategory.10-brand',
  '20-thi-truong': 'kbCategory.20-thi-truong',
  '30-kenh': 'kbCategory.30-kenh',
  '40-du-lieu': 'kbCategory.40-du-lieu',
  '90-ket-qua': 'kbCategory.90-ket-qua',
}

/** Checkmark prefix shown on selected skill and tool toggle buttons. */
const CHECKMARK_PREFIX = '\u2713 '

/** Ordered architecture layers for the integrated Team Architecture tab. */
const TEAM_DIAGRAM_LAYERS: readonly { id: DiagramNode['layer']; label: MessageKey; description: MessageKey }[] = [
  { id: 'leader', label: 'diagram.layer.leader.label', description: 'diagram.layer.leader.description' },
  { id: 'research', label: 'diagram.layer.research.label', description: 'diagram.layer.research.description' },
  { id: 'content', label: 'diagram.layer.content.label', description: 'diagram.layer.content.description' },
  { id: 'channel', label: 'diagram.layer.channel.label', description: 'diagram.layer.channel.description' },
  { id: 'measure', label: 'diagram.layer.measure.label', description: 'diagram.layer.measure.description' },
]

/** Localized role titles for the architecture diagram cards. */
const DIAGRAM_ROLE_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  'marketing-leader': 'diagram.role.marketingLeader',
  'market-research': 'diagram.role.marketResearch',
  'content-writer': 'diagram.role.contentWriter',
  'seo-technical': 'diagram.role.seoTechnical',
  'web-technical': 'diagram.role.webTechnical',
  'social-media': 'diagram.role.socialMedia',
  'paid-media': 'diagram.role.paidMedia',
  'email-crm': 'diagram.role.emailCrm',
  'design-video': 'diagram.role.designVideo',
  analytics: 'diagram.role.analytics',
  'community-care': 'diagram.role.communityCare',
}

type TeamTab = 'config' | 'diagram'

function readTeamTabFromHash(): TeamTab {
  const hash = window.location.hash.replace(/^#\/?/, '')
  const [path, query = ''] = hash.split('?')
  if (path !== 'doi-agent') return 'config'
  return new URLSearchParams(query).get('tab') === 'diagram' ? 'diagram' : 'config'
}

interface KnowledgePermission {
  readonly category: string
  readonly canRead: boolean
  readonly canWrite: boolean
}

/** Local editable configuration draft for a single agent member. */
interface AgentDraft {
  readonly enabled: boolean
  readonly modelFk: string
  /** Ordered list of fallback model IDs tried if the primary model fails. */
  readonly fallbackModelFks: readonly string[]
  readonly tier: ModelTier
  readonly skills: readonly string[]
  readonly tools: readonly string[]
  readonly knowledge: readonly KnowledgePermission[]
}

function ScreenErrorAlert({ error }: { error: ApiError }): ReactNode {
  const { t } = useI18n()
  return (
    <Alert tone="error">
      {error.message}
      {error.needsConfiguration ? ` ${t('team.finishSetup')}` : null}
    </Alert>
  )
}

/** Resolve localized label for standard knowledge categories, keeping custom codes verbatim. */
function getCategoryLabel(code: string, t: (key: MessageKey) => string): string {
  const key = CATEGORY_LABEL_KEY[code]
  return key ? t(key) : code
}

/** Build a complete sorted permission list combining standard and server-returned categories. */
function buildFullKnowledgePermissions(member: TeamMemberView): KnowledgePermission[] {
  const existing = new Map(member.knowledge.map((permission) => [permission.category, permission]))
  const codes = new Set<string>(KB_CATEGORIES.map((category) => category.code))
  for (const permission of member.knowledge) codes.add(permission.category)
  return [...codes].sort().map((code) => {
    const permission = existing.get(code)
    return { category: code, canRead: permission?.canRead ?? false, canWrite: permission?.canWrite ?? false }
  })
}

function buildAgentDrafts(team: TeamResponse): Record<string, AgentDraft> {
  const map: Record<string, AgentDraft> = {}
  for (const member of team.members) {
    map[member.role] = {
      enabled: member.enabled,
      modelFk: member.modelFk ?? '',
      fallbackModelFks: [...member.fallbackModelFks],
      tier: member.tier,
      skills: member.skills.map((skill) => skill.name),
      tools: [...member.tools],
      knowledge: buildFullKnowledgePermissions(member),
    }
  }
  return map
}

function isMemberDraftDirty(member: TeamMemberView, draft: AgentDraft): boolean {
  if (draft.enabled !== member.enabled) return true
  if (draft.modelFk !== (member.modelFk ?? '')) return true
  if (draft.tier !== member.tier) return true
  if (draft.fallbackModelFks.join(',') !== member.fallbackModelFks.join(',')) return true
  const memberSkills = [...member.skills.map((s) => s.name)].sort().join(',')
  const draftSkills = [...draft.skills].sort().join(',')
  if (memberSkills !== draftSkills) return true
  const memberTools = [...member.tools].sort().join(',')
  const draftTools = [...draft.tools].sort().join(',')
  if (memberTools !== draftTools) return true
  const baseKnowledge = buildFullKnowledgePermissions(member)
  if (baseKnowledge.length !== draft.knowledge.length) return true
  for (let i = 0; i < baseKnowledge.length; i += 1) {
    if (
      baseKnowledge[i]?.category !== draft.knowledge[i]?.category ||
      baseKnowledge[i]?.canRead !== draft.knowledge[i]?.canRead ||
      baseKnowledge[i]?.canWrite !== draft.knowledge[i]?.canWrite
    ) {
      return true
    }
  }
  return false
}

/** Screen for configuring the company's marketing agent roster. */
export function AgentTeamScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate?: (route: RouteId) => void
}): ReactNode {
  const { t, formatNumber } = useI18n()
  const { company } = useSession()
  const canManage = company?.role === 'owner' || company?.role === 'admin'
  const [data, setData] = useState<TeamResponse | null>(null)
  const [drafts, setDrafts] = useState<Record<string, AgentDraft>>({})
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)
  const [expandedByRole, setExpandedByRole] = useState<Record<string, boolean>>({})
  const [savingRole, setSavingRole] = useState<string | null>(null)
  const [saveNoticeByRole, setSaveNoticeByRole] = useState<Record<string, string>>({})
  const [saveErrorByRole, setSaveErrorByRole] = useState<Record<string, string>>({})
  /** Pending fallback model selection per agent card. */
  const [pendingFallbackByRole, setPendingFallbackByRole] = useState<Record<string, string>>({})
  /** Controls visibility of the bulk quick model configuration dialog. */
  const [quickDialogOpen, setQuickDialogOpen] = useState(false)
  /** Summary from the most recent bulk quick-config save. */
  const [quickSavedCount, setQuickSavedCount] = useState(0)
  const [activeTab, setActiveTab] = useState<TeamTab>(readTeamTabFromHash)
  const [diagramData, setDiagramData] = useState<DiagramResponse | null>(null)
  const [diagramLoading, setDiagramLoading] = useState(false)
  const [diagramError, setDiagramError] = useState<string | null>(null)

  useEffect(() => {
    const onHashChange = () => setActiveTab(readTeamTabFromHash())
    window.addEventListener('hashchange', onHashChange)
    return () => window.removeEventListener('hashchange', onHashChange)
  }, [])

  const selectTeamTab = useCallback((tab: TeamTab) => {
    setActiveTab(tab)
    const nextHash = tab === 'diagram' ? '#/doi-agent?tab=diagram' : '#/doi-agent'
    if (window.location.hash !== nextHash) {
      history.replaceState(null, '', nextHash)
    }
  }, [])

  useEffect(() => {
    if (activeTab !== 'diagram') return
    let cancelled = false
    setDiagramLoading(true)
    setDiagramError(null)
    api
      .diagram(companyId)
      .then((result) => {
        if (!cancelled) setDiagramData(result)
      })
      .catch((cause: unknown) => {
        if (!cancelled) {
          setDiagramError(cause instanceof ApiError ? cause.message : t('common.cannotConnectServer'))
        }
      })
      .finally(() => {
        if (!cancelled) setDiagramLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [activeTab, companyId, reloadTick, t])

  const diagramLayers = useMemo(() => {
    if (!diagramData) return []
    return TEAM_DIAGRAM_LAYERS.map((layer) => ({
      ...layer,
      nodes: diagramData.nodes.filter((node) => node.layer === layer.id),
    })).filter((layer) => layer.nodes.length > 0)
  }, [diagramData])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .team(companyId)
      .then((result) => {
        if (cancelled) return
        setData(result)
        setDrafts(buildAgentDrafts(result))
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(cause instanceof ApiError ? cause : new ApiError(0, 'network', t('common.cannotConnectServer')))
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  const dirtyRoles = useMemo(() => {
    const set = new Set<string>()
    for (const member of data?.members ?? []) {
      const draft = drafts[member.role]
      if (draft && isMemberDraftDirty(member, draft)) set.add(member.role)
    }
    return set
  }, [data, drafts])

  useEffect(() => {
    if (dirtyRoles.size === 0) return
    const warnUnload = (event: BeforeUnloadEvent) => {
      event.preventDefault()
      event.returnValue = ''
    }
    const warnLeave = (event: Event) => {
      if (!window.confirm(t('team.unsavedConfirm'))) event.preventDefault()
    }
    window.addEventListener('beforeunload', warnUnload)
    window.addEventListener('skill-leave', warnLeave)
    return () => {
      window.removeEventListener('beforeunload', warnUnload)
      window.removeEventListener('skill-leave', warnLeave)
    }
  }, [dirtyRoles.size, t])

  const summary = useMemo(() => {
    if (!data) return null
    const enabledCount = data.members.filter((member) => member.enabled).length
    const missingSkills = data.members.filter((member) => member.skills.length === 0).map((member) => member.displayName)
    const missingReadableCategories = data.members
      .filter((member) => !member.knowledge.some((permission) => permission.canRead))
      .map((member) => member.displayName)
    return { enabledCount, totalCount: data.members.length, missingSkills, missingReadableCategories }
  }, [data])

  function updateDraft(role: string, patch: Partial<AgentDraft>): void {
    setDrafts((previous) => {
      const current = previous[role]
      if (!current) return previous
      return { ...previous, [role]: { ...current, ...patch } }
    })
  }

  function toggleSkill(role: string, skillName: string): void {
    setDrafts((previous) => {
      const current = previous[role]
      if (!current) return previous
      const hasSkill = current.skills.includes(skillName)
      const skills = hasSkill ? current.skills.filter((item) => item !== skillName) : [...current.skills, skillName]
      return { ...previous, [role]: { ...current, skills } }
    })
  }

  function toggleTool(role: string, toolName: string): void {
    setDrafts((previous) => {
      const current = previous[role]
      if (!current) return previous
      const hasTool = current.tools.includes(toolName)
      const tools = hasTool ? current.tools.filter((item) => item !== toolName) : [...current.tools, toolName]
      return { ...previous, [role]: { ...current, tools } }
    })
  }

  function toggleKnowledgePermission(
    role: string,
    category: string,
    field: 'canRead' | 'canWrite',
    value: boolean,
  ): void {
    setDrafts((previous) => {
      const current = previous[role]
      if (!current) return previous
      const knowledge = current.knowledge.map((permission) =>
        permission.category === category ? { ...permission, [field]: value } : permission,
      )
      return { ...previous, [role]: { ...current, knowledge } }
    })
  }

  /** Append the selected fallback model to the end of the agent's list (up to 5). */
  function addFallbackModel(role: string): void {
    const modelId = pendingFallbackByRole[role] ?? ''
    const current = drafts[role]
    if (modelId.length === 0 || !current) return
    if (current.fallbackModelFks.includes(modelId) || current.fallbackModelFks.length >= 5) return
    updateDraft(role, { fallbackModelFks: [...current.fallbackModelFks, modelId] })
    setPendingFallbackByRole((previous) => ({ ...previous, [role]: '' }))
  }

  function removeFallbackModel(role: string, modelId: string): void {
    const current = drafts[role]
    if (!current) return
    updateDraft(role, { fallbackModelFks: current.fallbackModelFks.filter((id) => id !== modelId) })
  }

  function moveFallbackModel(role: string, index: number, delta: number): void {
    const current = drafts[role]
    if (!current) return
    const target = index + delta
    if (target < 0 || target >= current.fallbackModelFks.length) return
    const next = [...current.fallbackModelFks]
    const item = next[index]
    const swap = next[target]
    if (item === undefined || swap === undefined) return
    next[index] = swap
    next[target] = item
    updateDraft(role, { fallbackModelFks: next })
  }

  async function saveMember(member: TeamMemberView): Promise<void> {
    const draft = drafts[member.role]
    if (!draft) return
    setSavingRole(member.role)
    setSaveNoticeByRole((previous) => ({ ...previous, [member.role]: '' }))
    setSaveErrorByRole((previous) => ({ ...previous, [member.role]: '' }))
    try {
      const result = await api.updateTeamMember(companyId, member.role, {
        enabled: draft.enabled,
        tier: draft.tier,
        modelFk: draft.modelFk.length > 0 ? draft.modelFk : null,
        fallbackModelFks: [...draft.fallbackModelFks],
        skills: draft.skills,
        tools: draft.tools,
        knowledge: draft.knowledge,
      })
      // Sync server-derived fields (`modelLabel`, `providerName`) back into state.
      setData((previous) =>
        previous
          ? { ...previous, members: previous.members.map((item) => (item.role === member.role ? result.member : item)) }
          : previous,
      )
      setSaveNoticeByRole((previous) => ({ ...previous, [member.role]: t('team.saveSuccess', { name: member.displayName }) }))
    } catch (cause) {
      setSaveErrorByRole((previous) => ({
        ...previous,
        [member.role]: cause instanceof ApiError ? cause.message : t('team.saveError'),
      }))
    } finally {
      setSavingRole(null)
    }
  }

  if (loading && !data) {
    return (
      <PageContainer>
        <PageHeader>{t('nav.team')}</PageHeader>
        <LoadingSpinner label={t('team.loading')} />
      </PageContainer>
    )
  }

  if (error && !data) {
    return (
      <PageContainer>
        <PageHeader>{t('nav.team')}</PageHeader>
        <ScreenErrorAlert error={error} />
        <div style={{ marginTop: 12 }}>
          <Button variant="secondary" onClick={reload}>
            {t('common.retry')}
          </Button>
        </div>
      </PageContainer>
    )
  }

  if (!data || !summary) return null

  return (
    <PageContainer wide>
      <PageHeader description={t('team.subtitle')}>{t('nav.team')}</PageHeader>

      <div className="workflow__tabs" role="tablist" aria-label={t('nav.team')} style={{ marginBottom: 16 }}>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'config'}
          onClick={() => selectTeamTab('config')}
        >
          {t('team.tab.config')}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'diagram'}
          onClick={() => selectTeamTab('diagram')}
        >
          {t('team.tab.diagram')}
        </button>
      </div>

      {activeTab === 'diagram' ? (
        <div className="cot" style={{ gap: 16 }}>
          <div className="hang" style={{ justifyContent: 'flex-end' }}>
            <Button variant="secondary" small onClick={() => selectTeamTab('config')}>
              {t('team.editInConfig')}
            </Button>
          </div>
          {diagramLoading && !diagramData ? (
            <LoadingSpinner label={t('diagram.loading')} />
          ) : diagramError ? (
            <Alert tone="error">{diagramError}</Alert>
          ) : diagramData ? (
            <>
              <Card title={t('diagram.structure.title')} subtitle={t('diagram.structure.subtitle')}>
                <div className="so-do">
                  {diagramLayers.map((layer) => (
                    <div key={layer.id} className="so-do__lop">
                      <div className="so-do__nhan-lop">{t(layer.label)}</div>
                      <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginBottom: 8 }}>
                        {t(layer.description)}
                      </div>
                      <div className="luoi luoi--3">
                        {layer.nodes.map((node) => {
                          const isLeader = node.layer === 'leader'
                          const roleKey = DIAGRAM_ROLE_LABEL_KEY[node.role]
                          const displayName = roleKey ? t(roleKey) : node.label
                          const cardClass = [
                            'so-do__nut',
                            isLeader ? 'so-do__nut--leader' : '',
                            node.enabled ? '' : 'so-do__nut--tat',
                          ]
                            .filter(Boolean)
                            .join(' ')
                          return (
                            <div
                              key={node.id}
                              className={cardClass}
                              style={{ cursor: 'pointer' }}
                              onClick={() => {
                                setExpandedByRole((previous) => ({ ...previous, [node.role]: true }))
                                selectTeamTab('config')
                              }}
                            >
                              <div className="hang" style={{ justifyContent: 'space-between' }}>
                                <span className="so-do__ten">
                                  {isLeader ? `${t('diagram.agent.leaderMark')} ` : ''}
                                  {displayName}
                                </span>
                                {node.enabled ? null : <Badge tone="muted">{t('diagram.agent.disabled')}</Badge>}
                              </div>
                              <div className="so-do__meta">{node.role}</div>
                              <div className="so-do__meta">
                                {t('diagram.agent.model', {
                                  model: node.modelLabel ?? t('diagram.agent.modelUnassigned'),
                                  tier: t(TIER_LABEL_KEY[node.tier]),
                                })}
                              </div>
                              {node.skills.length > 0 ? (
                                <div className="so-do__meta" title={node.skills.join(', ')}>
                                  {t('diagram.agent.skills', { count: formatNumber(node.skills.length) })}
                                </div>
                              ) : (
                                <div className="so-do__meta" style={{ color: 'var(--mau-canh-bao)' }}>
                                  {t('diagram.agent.noSkills')}
                                </div>
                              )}
                              {node.tools.length > 0 ? (
                                <div className="so-do__meta" title={node.tools.join(', ')}>
                                  {t('diagram.agent.tools', { count: formatNumber(node.tools.length) })}
                                </div>
                              ) : null}
                              {node.knowledgeRead.length === 0 ? (
                                <div className="so-do__meta" style={{ color: 'var(--mau-loi)' }}>
                                  {t('diagram.agent.noKnowledge')}
                                </div>
                              ) : null}
                            </div>
                          )
                        })}
                      </div>
                    </div>
                  ))}
                </div>
              </Card>

              <Card title={t('diagram.permissions.title')} subtitle={t('diagram.permissions.subtitle')}>
                <table className="bang">
                  <thead>
                    <tr>
                      <th>Agent</th>
                      {diagramData.knowledge.map((category) => (
                        <th key={category.code} title={category.label}>
                          {category.code}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {diagramData.nodes.map((node) => (
                      <tr key={node.id}>
                        <td>
                          <div style={{ fontWeight: 600 }}>{node.label}</div>
                          <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{node.role}</div>
                        </td>
                        {diagramData.knowledge.map((category) => {
                          const canRead = node.knowledgeRead.includes(category.code)
                          const canWrite = node.knowledgeWrite.includes(category.code)
                          return (
                            <td key={category.code} style={{ textAlign: 'center' }}>
                              {canWrite ? (
                                <Badge tone="warning">{t('diagram.permissions.write')}</Badge>
                              ) : canRead ? (
                                <Badge tone="success">{t('diagram.permissions.read')}</Badge>
                              ) : (
                                <span style={{ color: 'var(--mau-chu-mo)' }}>{t('diagram.permissions.none')}</span>
                              )}
                            </td>
                          )
                        })}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </Card>
            </>
          ) : null}
        </div>
      ) : (
      <>
      {!canManage ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="info">{t('team.readOnlyHint')}</Alert>
        </div>
      ) : null}

      {data.models.length === 0 ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="warning">
            <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
              <span>{t('team.noModelsAlert')}</span>
              <Button
                small
                onClick={() => {
                  window.location.hash = '#/cai-dat?tab=providers'
                }}
              >
                {t('team.openSettingsProviders')}
              </Button>
            </div>
          </Alert>
        </div>
      ) : null}

      <div className="hang" style={{ marginBottom: 12, flexWrap: 'wrap' }}>
        <Button
          onClick={() => {
            setQuickSavedCount(0)
            setQuickDialogOpen(true)
          }}
          disabled={!canManage || data.models.length === 0}
          title={data.models.length === 0 ? t('team.quickNoModels') : undefined}
        >
          {t('team.quickOpen')}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            window.location.hash = '#/cai-dat?tab=routes'
          }}
        >
          {t('team.openSettingsRoutes')}
        </Button>
        {onNavigate ? (
          <Button variant="secondary" onClick={() => onNavigate('ky-nang')}>
            {t('nav.skills')} →
          </Button>
        ) : null}
      </div>

      {quickSavedCount > 0 ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="success">
            {t('team.quickSaved', { n: formatNumber(quickSavedCount) })}
          </Alert>
        </div>
      ) : null}

      <div className="luoi luoi--3" style={{ marginBottom: 16 }}>
        <StatCard
          label={t('team.enabledAgents')}
          value={`${formatNumber(summary.enabledCount)}/${formatNumber(summary.totalCount)}`}
        />
        <StatCard
          label={t('team.availableSkills')}
          value={formatNumber(data.availableSkills.length)}
          description={t('team.availableSkillsHint')}
        />
        <StatCard
          label={t('team.availableTools')}
          value={formatNumber(data.availableTools.length)}
          description={t('team.availableToolsHint')}
        />
        <StatCard
          label={t('team.needsApproval')}
          value={formatNumber(data.availableTools.filter((tool) => tool.requiresApproval).length)}
          tone="warning"
          description={t('team.needsApprovalHint')}
        />
      </div>

      {summary.missingSkills.length > 0 ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="warning">
            <strong>{t('team.noSkillsTitle')}</strong>{' '}
            {t('team.noSkillsBody', { members: summary.missingSkills.join(', ') })}
          </Alert>
        </div>
      ) : null}

      {summary.missingReadableCategories.length > 0 ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="warning">
            <strong>{t('team.noCategoriesTitle')}</strong>{' '}
            {t('team.noCategoriesBody', { members: summary.missingReadableCategories.join(', ') })}
          </Alert>
        </div>
      ) : null}

      {data.members.length === 0 ? <EmptyState>{t('team.empty')}</EmptyState> : null}

      {data.members.map((member) => {
        const draft = drafts[member.role]
        if (!draft) return null
        const expanded = expandedByRole[member.role] === true
        const dirty = dirtyRoles.has(member.role)
        const skillCount = draft.skills.length
        const readableCategoryCount = draft.knowledge.filter((permission) => permission.canRead).length
        return (
          <Card
            key={member.agentDefId}
            title={
              <span className="hang">
                {member.displayName}
                {member.isLeader ? <Badge tone="primary">Leader</Badge> : null}
                <Badge tone="muted">{member.role}</Badge>
                {member.requireApproval ? <Badge tone="warning">{t('team.needsApproval')}</Badge> : null}
                {dirty ? <Badge tone="warning">{t('team.unsavedBadge')}</Badge> : null}
              </span>
            }
            subtitle={member.description}
            action={
              <span className="hang">
                <label className="hang" style={{ gap: 6, fontSize: 13 }}>
                  <input
                    type="checkbox"
                    disabled={!canManage}
                    checked={draft.enabled}
                    onChange={(event) => updateDraft(member.role, { enabled: event.target.checked })}
                  />
                  {t('team.enabled')}
                </label>
                <Button variant="secondary" small onClick={() => setExpandedByRole((previous) => ({ ...previous, [member.role]: !expanded }))}>
                  {expanded ? t('team.collapse') : t('team.configure')}
                </Button>
                {canManage ? (
                  <Button
                    small
                    variant={dirty ? 'primary' : 'secondary'}
                    onClick={() => void saveMember(member)}
                    loading={savingRole === member.role}
                  >
                    {t('common.save')}
                  </Button>
                ) : null}
              </span>
            }
          >
            <div className="hang" style={{ marginBottom: 8 }}>
              <Badge tone="muted">{t('team.currentTier', { tier: t(TIER_LABEL_KEY[member.tier]) })}</Badge>
              <Badge tone="muted">
                {t('team.modelLabel', { model: member.modelLabel ?? t('team.defaultByTier') })}
              </Badge>
              <Badge tone="muted">
                {t('team.providerLabel', { provider: member.providerName ?? t('team.noValue') })}
              </Badge>
              <Badge tone={skillCount === 0 ? 'warning' : 'muted'}>
                {t('team.skillCount', { n: formatNumber(skillCount) })}
              </Badge>
              <Badge tone={draft.tools.length === 0 ? 'warning' : 'muted'}>
                {t('team.toolCount', { n: formatNumber(draft.tools.length) })}
              </Badge>
              <Badge tone={readableCategoryCount === 0 ? 'warning' : 'muted'}>
                {t('team.readableCategories', { n: formatNumber(readableCategoryCount) })}
              </Badge>
              <Badge tone="muted">{t('team.contextBudget', { n: formatNumber(member.contextBudgetTokens) })}</Badge>
            </div>

            {saveNoticeByRole[member.role] ? (
              <div style={{ marginBottom: 8 }}>
                <Alert tone="success">{saveNoticeByRole[member.role]}</Alert>
              </div>
            ) : null}
            {saveErrorByRole[member.role] ? (
              <div style={{ marginBottom: 8 }}>
                <Alert tone="error">{saveErrorByRole[member.role]}</Alert>
              </div>
            ) : null}

            {skillCount === 0 ? (
              <div style={{ marginBottom: 8 }}>
                <Alert tone="warning">{t('team.memberNoSkills')}</Alert>
              </div>
            ) : null}
            {readableCategoryCount === 0 ? (
              <div style={{ marginBottom: 8 }}>
                <Alert tone="warning">{t('team.memberNoCategories')}</Alert>
              </div>
            ) : null}
            {member.enabled && member.modelId === null ? (
              <div style={{ marginBottom: 8 }}>
                <Alert tone="warning">{t('team.noPrimaryModel')}</Alert>
              </div>
            ) : null}

            {expanded ? (
              <div className="cot" style={{ gap: 16, marginTop: 12 }}>
                <div className="luoi luoi--2">
                  <div>
                    <h3 className="card__tieu-de">Model</h3>
                    <SelectInput
                      value={draft.modelFk}
                      onChange={(value) => updateDraft(member.role, { modelFk: value })}
                      options={[
                        { value: '', label: t('team.useTierDefault') },
                        ...data.models.map((model) => ({
                          value: model.id,
                          label: t('team.modelOption', { model: model.label, provider: model.providerName }),
                        })),
                      ]}
                    />
                    <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginBottom: 0 }}>
                      {t('team.modelHint')}
                    </p>
                  </div>
                  <div>
                    <h3 className="card__tieu-de">Tier</h3>
                    <SelectInput
                      value={draft.tier}
                      onChange={(value) => {
                        const tier = MODEL_TIERS.find((item) => item === value)
                        if (tier) updateDraft(member.role, { tier })
                      }}
                      options={MODEL_TIERS.map((tier) => ({ value: tier, label: t(TIER_LABEL_KEY[tier]) }))}
                    />
                    <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginBottom: 0 }}>
                      {t('team.tierHint')}
                    </p>
                  </div>
                </div>

                <div>
                  <h3 className="card__tieu-de">
                    {t('team.fallbackHeading', { n: formatNumber(draft.fallbackModelFks.length) })}
                  </h3>
                  {draft.fallbackModelFks.length === 0 ? (
                    <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginBottom: 6 }}>
                      {t('team.fallbackEmpty')}
                    </p>
                  ) : null}
                  <div className="cot" style={{ gap: 6 }}>
                    {draft.fallbackModelFks.map((modelFk, index) => {
                      const model = data.models.find((item) => item.id === modelFk)
                      return (
                        <div key={modelFk} className="hang" style={{ gap: 8 }}>
                          <span style={{ fontSize: 13 }}>
                            {model
                              ? t('team.modelOption', { model: model.label, provider: model.providerName })
                              : modelFk}
                          </span>
                          <Button
                            variant="secondary"
                            small
                            disabled={index === 0}
                            onClick={() => moveFallbackModel(member.role, index, -1)}
                          >
                            {t('team.fallbackUp')}
                          </Button>
                          <Button
                            variant="secondary"
                            small
                            disabled={index === draft.fallbackModelFks.length - 1}
                            onClick={() => moveFallbackModel(member.role, index, 1)}
                          >
                            {t('team.fallbackDown')}
                          </Button>
                          <Button variant="danger" small onClick={() => removeFallbackModel(member.role, modelFk)}>
                            {t('team.fallbackRemoveTitle')}
                          </Button>
                        </div>
                      )
                    })}
                  </div>
                  <div className="hang" style={{ gap: 8, marginTop: 8, flexWrap: 'wrap' }}>
                    <SelectInput
                      value={pendingFallbackByRole[member.role] ?? ''}
                      onChange={(value) => setPendingFallbackByRole((previous) => ({ ...previous, [member.role]: value }))}
                      options={[
                        { value: '', label: t('team.fallbackAddPlaceholder') },
                        ...data.models
                          .filter(
                            (model) => !draft.fallbackModelFks.includes(model.id) && model.id !== draft.modelFk,
                          )
                          .map((model) => ({
                            value: model.id,
                            label: t('team.modelOption', { model: model.label, provider: model.providerName }),
                          })),
                      ]}
                    />
                    <Button
                      variant="secondary"
                      small
                      onClick={() => addFallbackModel(member.role)}
                      disabled={
                        (pendingFallbackByRole[member.role] ?? '').length === 0 || draft.fallbackModelFks.length >= 5
                      }
                    >
                      {t('team.fallbackAdd')}
                    </Button>
                  </div>
                  <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                    {t('team.fallbackHint')} {t('team.fallbackMax')}
                  </p>
                </div>

                <div>
                  <h3 className="card__tieu-de">{t('team.skillsHeading', { n: formatNumber(skillCount) })}</h3>
                  <a href="#/ky-nang">{t('nav.skills')} ↗</a>
                  <div className="hang">
                    {data.availableSkills.map((skill) => {
                      const selected = draft.skills.includes(skill.name)
                      return (
                        <Button
                          key={skill.name}
                          small
                          variant={selected ? 'primary' : 'secondary'}
                          onClick={() => toggleSkill(member.role, skill.name)}
                          title={skill.description}
                        >
                          {selected ? CHECKMARK_PREFIX : '+ '}
                          {skill.name}
                        </Button>
                      )
                    })}
                  </div>
                </div>

                <div>
                  <h3 className="card__tieu-de">{t('team.toolsHeading', { n: formatNumber(draft.tools.length) })}</h3>
                  <div className="hang">
                    {data.availableTools.map((tool) => {
                      const selected = draft.tools.includes(tool.name)
                      return (
                        <Button
                          key={tool.name}
                          small
                          variant={selected ? 'primary' : 'secondary'}
                          onClick={() => toggleTool(member.role, tool.name)}
                          title={tool.description}
                        >
                          {selected ? CHECKMARK_PREFIX : '+ '}
                          {tool.name}
                          {tool.requiresApproval ? t('team.toolApprovalMark') : ''}
                        </Button>
                      )
                    })}
                  </div>
                  <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('team.toolNote')}</p>
                </div>

                <div>
                  <h3 className="card__tieu-de">{t('team.permissionMatrix')}</h3>
                  <table className="bang">
                    <thead>
                      <tr>
                        <th>{t('team.category')}</th>
                        <th style={{ width: 90 }}>{t('team.read')}</th>
                        <th style={{ width: 90 }}>{t('team.write')}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {draft.knowledge.map((permission) => (
                        <tr key={permission.category}>
                          <td>
                            {getCategoryLabel(permission.category, t)}{' '}
                            <span style={{ color: 'var(--mau-chu-mo)' }}>({permission.category})</span>
                          </td>
                          <td>
                            <input
                              type="checkbox"
                              checked={permission.canRead}
                              onChange={(event) =>
                                toggleKnowledgePermission(member.role, permission.category, 'canRead', event.target.checked)
                              }
                            />
                          </td>
                          <td>
                            <input
                              type="checkbox"
                              checked={permission.canWrite}
                              onChange={(event) =>
                                toggleKnowledgePermission(member.role, permission.category, 'canWrite', event.target.checked)
                              }
                            />
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                  <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('team.matrixHint')}</p>
                </div>
              </div>
            ) : null}
          </Card>
        )
      })}

      <QuickModelConfigDialog
        open={quickDialogOpen}
        companyId={companyId}
        members={data.members}
        models={data.models}
        onClose={() => setQuickDialogOpen(false)}
        onComplete={(count) => {
          setQuickDialogOpen(false)
          setQuickSavedCount(count)
          // Reload from server so every row reflects persisted state even on partial errors.
          reload()
        }}
      />
      </>
      )}
    </PageContainer>
  )
}
