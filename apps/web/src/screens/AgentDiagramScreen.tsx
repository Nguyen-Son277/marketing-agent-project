/**
 * Agent team architecture diagram and live workflow monitor screen.
 *
 * Fetches live configuration from `/diagram` so updates to enabled agents,
 * assigned models, skills, tools, and knowledge permissions appear immediately.
 */
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import type { AgentRole, DiagramNode, DiagramResponse } from '@marketing-agent/shared'
import type { MessageKey } from '@marketing-agent/i18n'
import { api } from '../lib/api.ts'
import { WorkflowRealtime } from '../components/workflow/WorkflowRealtime.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { Alert, Badge, Card, LoadingSpinner, PageContainer, PageHeader } from '../components/ui.tsx'

/** Ordered architecture layers matching the API `layer` contract. */
const DIAGRAM_LAYERS: readonly { id: DiagramNode['layer']; label: MessageKey; description: MessageKey }[] = [
  { id: 'leader', label: 'diagram.layer.leader.label', description: 'diagram.layer.leader.description' },
  { id: 'research', label: 'diagram.layer.research.label', description: 'diagram.layer.research.description' },
  { id: 'content', label: 'diagram.layer.content.label', description: 'diagram.layer.content.description' },
  { id: 'channel', label: 'diagram.layer.channel.label', description: 'diagram.layer.channel.description' },
  { id: 'measure', label: 'diagram.layer.measure.label', description: 'diagram.layer.measure.description' },
]

/** Localized role titles for standard backend agent roles. */
const ROLE_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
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

/** Interactive architecture diagram, delegation flow, and live workflow monitor. */
export function AgentDiagramScreen({ companyId }: { companyId: string }): ReactNode {
  const { t, formatNumber, translateError } = useI18n()
  const [data, setData] = useState<DiagramResponse | null>(null)
  const [error, setError] = useState<unknown>(null)
  const [loading, setLoading] = useState(true)
  const [configCompanyId, setConfigCompanyId] = useState(companyId)
  const configIsStale = configCompanyId !== companyId
  const [activeTab, setActiveTab] = useState<'team' | 'flow' | 'workflow'>('team')
  const tabId = useId()
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([])
  const tabs = ['team', 'flow', 'workflow'] as const
  const tabKeys = ['diagram.tab.team', 'diagram.tab.flow', 'diagram.tab.workflow'] as const

  const onTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    let next = index
    if (event.key === 'ArrowRight') next = (index + 1) % tabs.length
    else if (event.key === 'ArrowLeft') next = (index + tabs.length - 1) % tabs.length
    else if (event.key === 'Home') next = 0
    else if (event.key === 'End') next = tabs.length - 1
    else return
    event.preventDefault()
    setActiveTab(tabs[next]!)
    tabRefs.current[next]?.focus()
  }

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setConfigCompanyId(companyId)
    setData(null)
    setError(null)
    void (async () => {
      try {
        const result = await api.diagram(companyId)
        if (!cancelled) setData(result)
      } catch (cause) {
        if (!cancelled) setError(cause)
      } finally {
        if (!cancelled) setLoading(false)
      }
    })()
    return () => {
      cancelled = true
    }
  }, [companyId])

  const nodesByLayer = useMemo(() => {
    if (!data) return []
    return DIAGRAM_LAYERS.map((layer) => ({
      ...layer,
      nodes: data.nodes.filter((node) => node.layer === layer.id),
    })).filter((layer) => layer.nodes.length > 0)
  }, [data])

  const enabledAgentCount = configIsStale ? 0 : data?.nodes.filter((node) => node.enabled).length ?? 0

  // Fall back to the raw backend role code if a newly added role has no translation key yet.
  const getRoleLabel = (role: string): string => {
    const key = ROLE_LABEL_KEY[role]
    return key ? t(key) : role
  }

  return (
    <PageContainer wide>
      <PageHeader
        description={t('diagram.subtitle', {
          enabled: formatNumber(enabledAgentCount),
          total: formatNumber(configIsStale ? 0 : data?.nodes.length ?? 0),
        })}
      >
        {t('diagram.title')}
      </PageHeader>

      <div className="workflow__tabs" role="tablist" aria-label={t('diagram.title')}>
        {tabs.map((tab, index) => (
          <button
            key={tab}
            type="button"
            role="tab"
            id={`${tabId}-${tab}`}
            aria-selected={activeTab === tab}
            aria-controls={`${tabId}-panel-${tab}`}
            tabIndex={activeTab === tab ? 0 : -1}
            ref={(element) => { tabRefs.current[index] = element }}
            onKeyDown={(event) => onTabKeyDown(event, index)}
            onClick={() => setActiveTab(tab)}
          >
            {t(tabKeys[index]!)}
          </button>
        ))}
      </div>

      {tabs.map((tab) => (
        <div
          key={tab}
          role="tabpanel"
          id={`${tabId}-panel-${tab}`}
          aria-labelledby={`${tabId}-${tab}`}
          hidden={activeTab !== tab}
          tabIndex={0}
          className="workflow__tab-panel"
        >
          {activeTab === tab && (
            tab === 'workflow' ? (
              <WorkflowRealtime key={companyId} companyId={companyId} />
            ) : loading || configIsStale ? (
              <LoadingSpinner label={t('diagram.loading')} />
            ) : error ? (
              <Alert tone="error">{translateError(error)}</Alert>
            ) : data ? (
              <>
                {activeTab === 'team' ? (
                  <>
                    <Card title={t('diagram.structure.title')} subtitle={t('diagram.structure.subtitle')}>
                      <div className="so-do">
                        {nodesByLayer.map((layer) => (
                          <div key={layer.id} className="so-do__lop">
                            <div className="so-do__nhan-lop">{t(layer.label)}</div>
                            <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginBottom: 8 }}>{t(layer.description)}</div>
                            <div className="luoi luoi--3">
                              {layer.nodes.map((node) => (
                                <AgentDiagramCard key={node.id} node={node} />
                              ))}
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
                            {data.knowledge.map((category) => (
                              <th key={category.code} title={category.label}>
                                {category.code}
                              </th>
                            ))}
                          </tr>
                        </thead>
                        <tbody>
                          {data.nodes.map((node) => (
                            <tr key={node.id}>
                              <td>
                                <div style={{ fontWeight: 600 }}>{node.label}</div>
                                <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{node.role}</div>
                              </td>
                              {data.knowledge.map((category) => {
                                const canRead = node.knowledgeRead.includes(category.code)
                                const canWrite = node.knowledgeWrite.includes(category.code)
                                return (
                                  <td key={category.code} style={{ textAlign: 'center' }}>
                                    {canWrite ? (
                                      <Badge tone="warning">{t('diagram.permissions.write')}</Badge>
                                    ) : canRead ? (
                                      <Badge tone="success">{t('diagram.permissions.read')}</Badge>
                                    ) : (
                                      // Use muted text token rather than border token for readable contrast in both themes.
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
                ) : (
                  <>
                    <Card title={t('diagram.flow.title')} subtitle={t('diagram.flow.subtitle')}>
                      <div className="luong">
                        {data.workflow.map((step, index) => (
                          <div key={step.id} className="luong__buoc">
                            <div className="luong__so">{index + 1}</div>
                            <div className="luong__noi-dung">
                              <div style={{ fontWeight: 650 }}>{step.title}</div>
                              <div style={{ color: 'var(--mau-chu-mo)', fontSize: 14 }}>{step.description}</div>
                            </div>
                          </div>
                        ))}
                      </div>
                    </Card>

                    <Card title={t('diagram.edges.title')} subtitle={t('diagram.edges.subtitle')}>
                      <table className="bang">
                        <thead>
                          <tr>
                            <th>{t('diagram.edges.from')}</th>
                            <th>{t('diagram.edges.to')}</th>
                            <th>{t('diagram.edges.kind')}</th>
                          </tr>
                        </thead>
                        <tbody>
                          {data.edges
                            .filter((edge) => edge.kind === 'delegates' || edge.kind === 'hands_off' || edge.kind === 'peer')
                            .map((edge, index) => (
                              <tr key={`${edge.from}-${edge.to}-${edge.kind}-${index}`}>
                                <td>{getRoleLabel(edge.from)}</td>
                                <td>{getRoleLabel(edge.to)}</td>
                                <td>
                                  {edge.kind === 'delegates'
                                    ? t('diagram.edges.delegates')
                                    : edge.kind === 'hands_off'
                                      ? t('diagram.edges.handsOff')
                                      : t('diagram.edges.peer')}
                                </td>
                              </tr>
                            ))}
                        </tbody>
                      </table>
                    </Card>
                  </>
                )}
              </>
            ) : null
          )}
        </div>
      ))}
    </PageContainer>
  )
}

/** Single agent card inside the layered team diagram displaying model, skills, and tools. */
function AgentDiagramCard({ node }: { node: DiagramNode }): ReactNode {
  const { t, formatNumber } = useI18n()
  const isLeader = node.layer === 'leader'
  const cardClass = ['so-do__nut', isLeader ? 'so-do__nut--leader' : '', node.enabled ? '' : 'so-do__nut--tat']
    .filter(Boolean)
    .join(' ')
  const roleKey = ROLE_LABEL_KEY[node.role]
  const displayName = roleKey ? t(roleKey) : node.label

  return (
    <div className={cardClass}>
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
          tier: t(`modelTier.${node.tier}`),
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
}

/** Canonical display order for marketing agent roles. */
export const AGENT_ROLE_DISPLAY_ORDER: readonly AgentRole[] = [
  'marketing-leader',
  'market-research',
  'seo-technical',
  'content-writer',
  'design-video',
  'social-media',
  'paid-media',
  'email-crm',
  'analytics',
  'community-care',
]
