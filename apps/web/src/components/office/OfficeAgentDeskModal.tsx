import { Component, useState, useEffect, useRef, useCallback, type ReactNode } from 'react'
import { normalizeOfficeTools } from './office-desk-data.ts'
import type { OfficeAgentDeskResponse, OfficeRoom } from '@marketing-agent/shared'
import { api } from '../../lib/api.ts'
import { useI18n } from '../../lib/i18n.tsx'
import { DEFAULT_ROLE_ICON, ROLE_ICONS } from './office-roles.ts'

interface OfficeAgentDeskModalProps {
  readonly isOpen: boolean
  readonly onClose: () => void
  readonly companyId: string
  readonly vacantRoom?: OfficeRoom
  readonly role: string | null
  readonly onOpenDispatchWithRole?: (role: string) => void
  readonly onOpenChat?: (role: string) => void
}

class DeskBoundary extends Component<{ children: ReactNode; fallback: (retry: () => void) => ReactNode }, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError() { return { failed: true } }
  render() { return this.state.failed ? this.props.fallback(() => this.setState({ failed: false })) : this.props.children }
}

/** Contain detail-panel failures without unmounting the office or its actors. */
export function OfficeAgentDeskModal(props: OfficeAgentDeskModalProps): ReactNode {
  const { t, locale } = useI18n()
  if (!props.isOpen || !props.role) return null
  const room = props.vacantRoom
  if (room) {
    const name = locale === 'en' ? room.nameEn : room.nameVi
    return <div className="office-modal-backdrop" onClick={props.onClose}>
      <div className="office-modal" role="dialog" aria-modal="true" aria-label={name} onClick={event => event.stopPropagation()}>
        <div className="office-modal__header"><h3>{name}</h3><button type="button" className="office-btn-icon" aria-label={t('office.actions.close')} onClick={props.onClose}>✕</button></div>
        <div className="office-modal__body"><p>{locale === 'en' ? room.descriptionEn : room.descriptionVi}</p><p>{t('office.desk.vacantRoom')}</p></div>
      </div>
    </div>
  }
  return <DeskBoundary key={`${props.companyId}:${props.role}`} fallback={retry => <div className="office-modal-backdrop" onClick={props.onClose}>
    <div className="office-modal" role="dialog" aria-modal="true" onClick={event => event.stopPropagation()}>
      <div className="office-modal__header"><strong>{t('office.desk.employeeDetails')}</strong><button type="button" className="office-btn-icon" onClick={props.onClose} aria-label={t('office.actions.close')}>✕</button></div>
      <div className="office-modal__body" role="alert"><p>{t('office.desk.boundaryError')}</p><button type="button" onClick={retry}>{t('common.retry')}</button></div>
    </div>
  </div>}><OfficeAgentDeskContent {...props} /></DeskBoundary>
}

function OfficeAgentDeskContent({
  isOpen,
  onClose,
  companyId,
  role,
  onOpenDispatchWithRole,
  onOpenChat,
}: OfficeAgentDeskModalProps): ReactNode {
  const { t, locale } = useI18n()
  const [error, setError] = useState<string | null>(null)
  const mounted = useRef(true)
  const requestId = useRef(0)
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; requestId.current++ } }, [])
  const [data, setData] = useState<OfficeAgentDeskResponse | null>(null)
  const [loading, setLoading] = useState(false)
  const [pingMessage, setPingMessage] = useState<string | null>(null)
  const [pinging, setPinging] = useState(false)

  const loadDesk = useCallback(async () => {
    if (!role) return
    const id = ++requestId.current
    const current = () => mounted.current && requestId.current === id
    setLoading(true)
    setError(null)
    setData(null)
    setPingMessage(null)
    try {
      const res = await api.officeDesk(companyId, role)
      if (current()) setData({ ...res, tools: normalizeOfficeTools(res.tools) })
    } catch {
      if (current()) setError(t('office.desk.loadError'))
    } finally {
      if (current()) setLoading(false)
    }
  }, [companyId, role, t])

  useEffect(() => {
    if (isOpen && role) {
      loadDesk()
    }
  }, [isOpen, role, loadDesk])

  const handlePing = async () => {
    if (!role) return
    const id = requestId.current
    const current = () => mounted.current && requestId.current === id
    setPinging(true)
    try {
      const res = await api.officePing(companyId, role)
      if (current()) setPingMessage(res.message || t('office.desk.pokeResponse'))
    } catch {
      if (current()) setPingMessage(t('office.desk.pingError'))
    } finally {
      if (current()) setPinging(false)
    }
  }

  if (!isOpen || !role) return null

  const icon = ROLE_ICONS[role] ?? DEFAULT_ROLE_ICON

  return (
    <div className="office-modal-backdrop" onClick={onClose}>
      <div className="office-modal" role="dialog" aria-modal="true" aria-label={t('office.desk.employeeDetails')} onClick={(e) => e.stopPropagation()}>
        {/* Modal Header */}
        <div className="office-modal__header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '14px' }}>
            <div
              style={{
                width: '48px',
                height: '48px',
                borderRadius: '50%',
                background: '#EEF2F6',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                fontSize: '26px',
              }}
            >
              {icon}
            </div>
            <div>
              <h3 style={{ margin: 0, fontSize: '18px', fontWeight: 700 }}>
                {data?.agent.personaName || data?.agent.displayName || role}
              </h3>
              <p style={{ margin: '2px 0 0 0', fontSize: '12px', color: '#64748B' }}>
                {data?.agent.name || role} • {t('office.desk.title')}
              </p>
            </div>
          </div>
          <button
            type="button"
            className="office-btn-icon"
            onClick={onClose}
            style={{ width: '32px', height: '32px' }}
          >
            ✕
          </button>
        </div>

        {/* Modal Body */}
        <div className="office-modal__body">
          {loading && (
            <div style={{ textAlign: 'center', padding: '40px 0', color: '#6B7280' }}>
              {t('office.desk.loading')}
            </div>
          )}

          {error && <div role="alert"><p>{error}</p><button type="button" onClick={loadDesk}>{t('common.retry')}</button></div>}

          {pingMessage && (
            <div
              style={{
                padding: '12px 16px',
                borderRadius: '12px',
                background: '#DCFCE7',
                color: '#15803D',
                fontSize: '13px',
                fontWeight: 600,
                display: 'flex',
                alignItems: 'center',
                gap: '8px',
              }}
            >
              <span>🔔</span>
              <span>{pingMessage}</span>
            </div>
          )}

          {data && (
            <>
              {/* Thẻ thông số cấu hình AI Model */}
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(130px, 1fr))',
                  gap: '12px',
                  background: 'var(--office-grid-tile)',
                  padding: '14px',
                  borderRadius: '16px',
                }}
              >
                <div>
                  <div style={{ fontSize: '11px', color: '#64748B' }}>{t('office.desk.modelTier')}</div>
                  <div style={{ fontSize: '14px', fontWeight: 700, textTransform: 'uppercase', color: '#2563EB' }}>
                    {data.agent.tier || 'Standard'}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: '11px', color: '#64748B' }}>{t('office.desk.activeModel')}</div>
                  <div style={{ fontSize: '13px', fontWeight: 600 }}>
                    {data.agent.modelLabel || t('office.desk.defaultModel')}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: '11px', color: '#64748B' }}>{t('office.desk.tokensUsed')}</div>
                  <div style={{ fontSize: '14px', fontWeight: 700, color: '#2563EB' }}>
                    {(data.agent.stats?.tokensUsedToday ?? 0).toLocaleString()}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: '11px', color: '#64748B' }}>{t('office.desk.tasksCompleted')}</div>
                  <div style={{ fontSize: '14px', fontWeight: 700, color: '#16A34A' }}>
                    {data.agent.stats?.tasksCompletedToday ?? 0}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: '11px', color: '#64748B' }}>{t('office.desk.costToday')}</div>
                  <div style={{ fontSize: '14px', fontWeight: 700, color: '#D97706' }}>
                    ${(data.agent.stats?.costUsdToday ?? 0).toFixed(4)}
                  </div>
                </div>
              </div>

              {/* Kỹ năng & Công cụ */}
              <div>
                <h4 style={{ margin: '0 0 8px 0', fontSize: '13px', fontWeight: 700 }}>
                  🛠️ {t('office.desk.tools')} & {t('office.desk.skills')}
                </h4>
                <div style={{ display: 'flex', flexWrap: 'wrap', gap: '6px' }}>
                  {data.tools.map((tool) => (
                    <span
                      key={tool}
                      style={{
                        padding: '4px 8px',
                        borderRadius: '6px',
                        background: '#EEF2F6',
                        fontSize: '11px',
                        fontFamily: 'monospace',
                        color: '#334155',
                      }}
                    >
                      {tool}
                    </span>
                  ))}
                  {data.skills.map((skill) => (
                    <a href={`#/ky-nang?skill=${encodeURIComponent(skill.name)}`}
                      key={skill.name}
                      style={{
                        padding: '4px 8px',
                        borderRadius: '6px',
                        background: '#FEF3C7',
                        fontSize: '11px',
                        color: '#92400E',
                        fontWeight: 500,
                      }}
                    >
                      ★ {skill.name}
                    </a>
                  ))}
                </div>
              </div>

              {/* Sản phẩm gần nhất */}
              <div>
                <h4 style={{ margin: '0 0 8px 0', fontSize: '13px', fontWeight: 700 }}>
                  📦 {t('office.desk.recentArtifacts')}
                </h4>
                {data.recentArtifacts.length === 0 ? (
                  <p style={{ margin: 0, fontSize: '12px', color: '#94A3B8' }}>
                    {t('office.desk.noArtifacts')}
                  </p>
                ) : (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
                    {data.recentArtifacts.map((art) => (
                      <div
                        key={art.id}
                        style={{
                          padding: '8px 12px',
                          borderRadius: '8px',
                          border: '1px solid #E2E8F0',
                          fontSize: '12px',
                          display: 'flex',
                          justifyContent: 'space-between',
                          alignItems: 'center',
                        }}
                      >
                        <span style={{ fontWeight: 600 }}>{art.name}</span>
                        <span style={{ color: '#64748B', fontSize: '11px' }}>{art.kind}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* Phạm vi kho kiến thức được cấp */}
              {data.knowledge.length > 0 && (
                <div>
                  <h4 style={{ margin: '0 0 8px 0', fontSize: '13px', fontWeight: 700 }}>
                    📚 {t('office.desk.knowledge')}
                  </h4>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: '6px' }}>
                    {data.knowledge.map((entry) => (
                      <span
                        key={entry.category}
                        title={`${entry.category}${entry.canWrite ? ' · write' : ''}`}
                        style={{
                          padding: '4px 8px',
                          borderRadius: '6px',
                          fontSize: '11px',
                          fontWeight: 500,
                          background: entry.canWrite ? '#DCFCE7' : '#EFF6FF',
                          color: entry.canWrite ? '#15803D' : '#1D4ED8',
                        }}
                      >
                        {entry.canWrite ? '✎ ' : '👁 '}
                        {entry.category}
                      </span>
                    ))}
                  </div>
                </div>
              )}

              {/* Nhật ký trao đổi gần nhất */}
              <div>
                <h4 style={{ margin: '0 0 8px 0', fontSize: '13px', fontWeight: 700 }}>
                  💬 {t('office.desk.recentMessages')}
                </h4>
                {data.recentMessages.length === 0 ? (
                  <p style={{ margin: 0, fontSize: '12px', color: '#94A3B8' }}>
                    {t('office.desk.noMessages')}
                  </p>
                ) : (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
                    {data.recentMessages.map((message) => (
                      <div
                        key={message.id}
                        style={{
                          padding: '8px 12px',
                          borderRadius: '8px',
                          border: '1px solid #E2E8F0',
                          fontSize: '12px',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: '3px',
                        }}
                      >
                        <div style={{ display: 'flex', justifyContent: 'space-between', gap: '8px', color: '#64748B', fontSize: '11px' }}>
                          <span style={{ fontWeight: 600 }}>{message.fromAgent} → {message.toAgent}</span>
                          <time dateTime={message.createdAt}>{new Date(message.createdAt).toLocaleTimeString(locale === 'en' ? 'en-US' : 'vi-VN', { hour: '2-digit', minute: '2-digit' })}</time>
                        </div>
                        <span style={{ lineHeight: 1.45 }}>{message.contentMd.slice(0, 180)}{message.contentMd.length > 180 ? '…' : ''}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* Action buttons */}
              <div style={{ display: 'flex', gap: '10px', marginTop: '10px' }}>
                <button
                  type="button"
                  onClick={handlePing}
                  disabled={pinging}
                  style={{
                    flex: 1,
                    padding: '10px 16px',
                    borderRadius: '12px',
                    border: '1px solid #D1D5DB',
                    background: '#F8FAFC',
                    fontWeight: 600,
                    fontSize: '13px',
                    cursor: pinging ? 'not-allowed' : 'pointer',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    gap: '6px',
                  }}
                >
                  <span>👋</span>
                  <span>{t('office.actions.ping')}</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    onClose()
                    onOpenChat?.(role)
                  }}
                  style={{
                    flex: 1,
                    padding: '10px 16px',
                    borderRadius: '12px',
                    border: '1px solid #D1D5DB',
                    background: '#F8FAFC',
                    fontWeight: 600,
                    fontSize: '13px',
                    cursor: 'pointer',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    gap: '6px',
                  }}
                >
                  <span>💬</span>
                  <span>{t('office.actions.chatWithAgent')}</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    onClose()
                    onOpenDispatchWithRole?.(role)
                  }}
                  style={{
                    flex: 1.5,
                    padding: '10px 16px',
                    borderRadius: '12px',
                    border: 'none',
                    background: '#2563EB',
                    color: '#FFFFFF',
                    fontWeight: 600,
                    fontSize: '13px',
                    cursor: 'pointer',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    gap: '6px',
                    boxShadow: '0 4px 12px rgba(37, 99, 235, 0.25)',
                  }}
                >
                  <span>⚡</span>
                  <span>{t('office.actions.dispatch')}</span>
                </button>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  )
}
