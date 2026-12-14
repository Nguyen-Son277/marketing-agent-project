/**
 * Màn hình Văn phòng AI 3D Trực quan (AI Office Campus) - #/van-phong
 * Mô phỏng khuôn viên văn phòng isometric 3D phong cách pastel sống động.
 */
import { useState, useEffect, useCallback, useMemo, useRef, type ReactNode } from 'react'
import type { OfficeOverviewResponse, OfficeRoom, OfficeInteraction } from '@marketing-agent/shared'
import { arrangeOfficeRooms } from '../components/office/office-motion.ts'
import { useOfficeMotion, useReducedOfficeMotion } from '../components/office/useOfficeMotion.ts'
import { api } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useOfficeRealtime } from '../lib/useOfficeRealtime.ts'
import { OfficeCampusCanvas } from '../components/office/OfficeCampusCanvas.tsx'
import { OfficePersonnelDock } from '../components/office/OfficePersonnelDock.tsx'
import { OfficeTaskDispatchDrawer } from '../components/office/OfficeTaskDispatchDrawer.tsx'
import { OfficeAgentDeskModal } from '../components/office/OfficeAgentDeskModal.tsx'
import { OfficeViewportControls } from '../components/office/OfficeViewportControls.tsx'
import type { OfficeFilterStatus } from '../components/office/office-roles.ts'
import type { RouteId } from '../Shell.tsx'
import '../components/office/office.css'

interface VanPhongAIProps {
  readonly companyId: string
  readonly onNavigate?: (route: RouteId) => void
}

export function VanPhongAI({ companyId, onNavigate }: VanPhongAIProps): ReactNode {
  const { t, locale } = useI18n()
  const reducedMotion = useReducedOfficeMotion()
  const [liveInteractions, setLiveInteractions] = useState<readonly OfficeInteraction[]>([])
  const currentCompany = useRef(companyId)
  currentCompany.current = companyId
  const requestSequence = useRef(0)
  // `t` đổi danh tính khi đổi ngôn ngữ; giữ qua ref để callback tải dữ liệu không
  // phải nằm trong dependency và không bị gọi lại chỉ vì người dùng chuyển VI/EN.
  const translate = useRef(t)
  translate.current = t
  useEffect(() => { setLiveInteractions([]); setData(null); setError(null); setLoading(true); setSelectedRole(null); setIsDeskModalOpen(false); setIsDispatchDrawerOpen(false) }, [companyId])

  const [data, setData] = useState<OfficeOverviewResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)

  // Viewport camera state
  const [zoom, setZoom] = useState(1.1)
  const [pan, setPan] = useState({ x: 0, y: 0 })
  const [viewMode, setViewMode] = useState<'campus' | 'floorplan'>('campus')
  const [filterStatus, setFilterStatus] = useState<OfficeFilterStatus>('all')

  // Selected Agent & Modals
  const [selectedRole, setSelectedRole] = useState<string | null>(null)
  const [isDeskModalOpen, setIsDeskModalOpen] = useState(false)
  const [isDispatchDrawerOpen, setIsDispatchDrawerOpen] = useState(false)
  const [dispatchAssigneeRole, setDispatchAssigneeRole] = useState<string | null>(null)

  const loadOverview = useCallback(async () => {
    const sequence = ++requestSequence.current
    const isCurrent = () => currentCompany.current === companyId && sequence === requestSequence.current
    try {
      const res = await api.officeOverview(companyId)
      if (!isCurrent()) return
      setData(res)
      setError(null)
    } catch (err: unknown) {
      if (!isCurrent()) return
      console.error('Failed to load office overview:', err)
      setError(err instanceof Error ? err.message : translate.current('office.loadError'))
    } finally {
      if (isCurrent()) setLoading(false)
    }
  }, [companyId])

  useEffect(() => {
    loadOverview()
  }, [loadOverview])

  // Real-time synchronization
  const { connectionStatus, manualRefresh } = useOfficeRealtime({
    companyId,
    onRefresh: loadOverview,
    onInteraction: (interaction) => setLiveInteractions(previous => [...previous.filter(item => item.messageId !== interaction.messageId), interaction].slice(-100)),
  })

  // Camera Pan and Zoom helpers
  const handleZoomIn = useCallback(() => {
    setZoom((z) => Math.min(Number((z + 0.15).toFixed(2)), 2.2))
  }, [])

  const handleZoomOut = useCallback(() => {
    setZoom((z) => Math.max(Number((z - 0.15).toFixed(2)), 0.45))
  }, [])

  const handleResetView = useCallback(() => {
    setZoom(1.1)
    setPan({ x: 0, y: 0 })
  }, [])

  // Danh sách phòng ban an toàn, hỗ trợ cả data.campus.rooms và data.rooms
  const allRooms = useMemo<readonly OfficeRoom[]>(() => {
    if (!data) return []
    return arrangeOfficeRooms(data.campus?.rooms ?? (data as { rooms?: readonly OfficeRoom[] }).rooms ?? [])
  }, [data?.campus?.rooms, data?.rooms])

  const interactions = useMemo(() => {
    const byId = new Map<string, OfficeInteraction>()
    for (const interaction of [...(data?.recentInteractions ?? []), ...liveInteractions]) byId.set(interaction.messageId, interaction)
    return [...byId.values()].sort((a, b) => b.createdAt.localeCompare(a.createdAt)).slice(0, 100)
  }, [data?.recentInteractions, liveInteractions])
  const { poses, meetings } = useOfficeMotion(companyId, data?.agents ?? [], allRooms, interactions, data !== null, reducedMotion)

  // Khi chọn Agent từ Dock Bar: Tự động di chuyển camera đến phòng của Agent
  const handleSelectAgentFromDock = useCallback((role: string) => {
    setSelectedRole(role)
    const room = allRooms.find((r) => r.role === role)
    if (room) {
      const surface = document.querySelector('.office-render-surface')?.getBoundingClientRect()
      const minX = Math.min(...allRooms.map(r => r.gridX / 100)), maxX = Math.max(...allRooms.map(r => (r.gridX + r.width) / 100))
      const minZ = Math.min(...allRooms.map(r => r.gridY / 100)), maxZ = Math.max(...allRooms.map(r => (r.gridY + r.height) / 100))
      const point = poses[role]?.position ?? [(room.gridX + room.width / 2) / 100, 0, (room.gridY + room.height / 2) / 100]
      const dx = point[0]! - (minX + maxX) / 2, dz = point[2]! - (minZ + maxZ) / 2
      const isPlan = viewMode === 'floorplan'
      const rx = isPlan ? 1 : -0.814, rz = isPlan ? 0 : -0.581
      const ux = isPlan ? 0 : -0.420, uz = isPlan ? -1 : 0.588
      const width = maxX - minX + 1.5, depth = maxZ - minZ + 1.5
      const fit = Math.min((surface?.width ?? 1000) / (Math.abs(rx) * width + Math.abs(rz) * depth), (surface?.height ?? 600) / (Math.abs(ux) * width + Math.abs(uz) * depth + (isPlan ? 0.8 : 2.3))) * 0.92
      setPan({ x: -(dx * rx + dz * rz) * fit * 1.5, y: (dx * ux + dz * uz) * fit * 1.5 })
      setZoom(1.5)
    }
    setIsDeskModalOpen(true)
  }, [allRooms, poses, viewMode])

  const handleSelectRoomFromCanvas = useCallback((role: string) => {
    setSelectedRole(role)
    setIsDeskModalOpen(true)
  }, [])

  const handleOpenDispatch = useCallback((role?: string) => {
    setDispatchAssigneeRole(role || selectedRole || null)
    setIsDispatchDrawerOpen(true)
  }, [selectedRole])

  const handleOpenChat = useCallback(() => {
    setIsDeskModalOpen(false)
    onNavigate?.('trao-doi')
  }, [onNavigate])

  const handleOpenTaskBoard = useCallback(() => {
    onNavigate?.('cong-viec')
  }, [onNavigate])

  // Lọc agents theo bộ lọc. Scene giữ mọi actor; bộ lọc chỉ làm mờ phần còn lại.
  const filteredAgents = useMemo(() => {
    if (!data?.agents) return []
    if (filterStatus === 'all') return data.agents
    return data.agents.filter((a) => a.status === filterStatus)
  }, [data, filterStatus])

  // Keep every actor in the world: filters affect emphasis, never interaction endpoints.
  const sceneAgents = useMemo(() => data?.agents ?? [], [data])
  const visibleRoles = useMemo(() => new Set(filteredAgents.map(agent => agent.role)), [filteredAgents])
  const dimmedRoles = useMemo(
    () => (filterStatus === 'all' ? [] : sceneAgents.filter(agent => !visibleRoles.has(agent.role)).map(agent => agent.role)),
    [filterStatus, sceneAgents, visibleRoles],
  )


  if (loading && !data) {
    return (
      <div className="office-campus" style={{ display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <div style={{ textAlign: 'center', color: '#64748B' }}>
          <div style={{ fontSize: '36px', marginBottom: '12px' }}>🏢</div>
          <div style={{ fontWeight: 600 }}>{t('common.loadingData')}</div>
        </div>
      </div>
    )
  }

  if (error && !data) {
    return (
      <div className="office-campus" style={{ display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <div style={{ textAlign: 'center', color: '#DC2626' }}>
          <div style={{ fontSize: '36px', marginBottom: '12px' }}>⚠️</div>
          <div style={{ fontWeight: 600 }}>{error}</div>
          <button
            type="button"
            onClick={loadOverview}
            style={{
              marginTop: '16px',
              padding: '8px 18px',
              borderRadius: '8px',
              border: 'none',
              background: '#2563EB',
              color: '#FFF',
              cursor: 'pointer',
            }}
          >
            {t('common.retry')}
          </button>
        </div>
      </div>
    )
  }

  const stats = data?.stats ?? {
    totalAgents: 11,
    workingAgents: 0,
    tasksToday: 0,
    totalCostTodayUsd: 0,
  }

  return (
    <div className="office-campus">
      {/* Top Header Floating Card */}
      <div className="office-header">
        <div className="office-title-card">
          <div className="office-title-card__icon">🏢</div>
          <div>
            <h1 className="office-title-card__title">
              <span>{t('office.title')}</span>
              <span className={`office-connection-pill ${connectionStatus === 'reconnecting' ? 'office-connection-pill--reconnecting' : ''}`}>
                <span className="office-connection-pill__dot" />
                <span>
                  {connectionStatus === 'connected'
                    ? t('office.stats.connected')
                    : connectionStatus === 'reconnecting'
                    ? t('office.stats.reconnecting')
                    : t('office.stats.realtime')}
                </span>
              </span>
            </h1>
            <p className="office-title-card__subtitle">{t('office.subtitle')}</p>
          </div>
        </div>

        {/* Live Metrics Bar */}
        <div className="office-stats-bar">
          <div className="office-stat-item">
            <span>👥</span>
            <span>{t('office.stats.totalAgents')}:</span>
            <span className="office-stat-item__val">{stats.totalAgents}</span>
          </div>
          <div className="office-stat-item">
            <span>⚡</span>
            <span>{t('office.stats.working')}:</span>
            <span className="office-stat-item__val" style={{ color: '#F59E0B' }}>
              {stats.workingAgents ?? stats.busyAgents ?? 0}
            </span>
          </div>
          <div className="office-stat-item">
            <span>📋</span>
            <span>{t('office.stats.tasksToday')}:</span>
            <span className="office-stat-item__val">
              {stats.tasksToday ?? stats.tasksCompletedToday ?? 0}
            </span>
          </div>
          <div className="office-stat-item">
            <span>💰</span>
            <span>{t('office.stats.costToday')}:</span>
            <span className="office-stat-item__val" style={{ color: '#16A34A' }}>
              ${(stats.totalCostTodayUsd ?? stats.costUsdToday ?? 0).toFixed(4)}
            </span>
          </div>
        </div>
      </div>

      {/* Viewport Camera & Mode Controls */}
      <OfficeViewportControls
        zoom={zoom}
        onZoomIn={handleZoomIn}
        onZoomOut={handleZoomOut}
        onResetView={handleResetView}
        viewMode={viewMode}
        onViewModeChange={setViewMode}
        filterStatus={filterStatus}
        onFilterChange={setFilterStatus}
      />

      {/* 3D Isometric Campus Canvas */}
      <OfficeCampusCanvas
        rooms={allRooms}
        agents={sceneAgents}
        poses={poses}
        reducedMotion={reducedMotion}
        dimmedRoles={dimmedRoles}
        selectedRole={selectedRole}
        onSelectRoom={handleSelectRoomFromCanvas}
        zoom={zoom}
        pan={pan}
        viewMode={viewMode}
        onPanChange={setPan}
        onZoomChange={setZoom}
      />

      <aside className="office-exchanges" aria-label={t('office.exchanges.title')}>
        <h2>{t('office.exchanges.title')} <span>{t('office.stats.realtime')}</span></h2>
        <p>{t('office.exchanges.disclaimer')}</p>
        {interactions.length === 0 && <div className="office-exchanges-empty">{t('office.exchanges.empty')}</div>}
        <ol>{interactions.slice(0, 4).map(interaction => {
          const from = sceneAgents.find(agent => agent.role === interaction.from), to = sceneAgents.find(agent => agent.role === interaction.to)
          const active = meetings.some(meeting => meeting.messageId === interaction.messageId)
          return <li key={interaction.messageId} className={active ? 'is-active' : ''}><strong>{from?.personaName ?? interaction.from} <span>→</span> {to?.personaName ?? interaction.to}</strong><small>{t(`office.exchanges.kind.${interaction.kind}` as never)} · {new Date(interaction.createdAt).toLocaleTimeString(locale === 'en' ? 'en-US' : 'vi-VN', { hour: '2-digit', minute: '2-digit' })}{active ? ` · ${t('office.exchanges.meeting')}` : ''}</small></li>
        })}</ol>
      </aside>
      {reducedMotion && meetings.length > 0 && <div className="office-reduced-meeting" role="status">{meetings.map(meeting => `${sceneAgents.find(agent => agent.role === meeting.from)?.personaName ?? meeting.from} ↔ ${sceneAgents.find(agent => agent.role === meeting.to)?.personaName ?? meeting.to}`).join(' · ')}</div>}

      {/* Bottom Personnel Dock Bar */}
      <OfficePersonnelDock
        agents={data?.agents ?? []}
        activeAgentRole={selectedRole}
        onSelectAgent={handleSelectAgentFromDock}
        onOpenDispatch={() => handleOpenDispatch()}
      />

      {/* Slide-over Task Dispatch Drawer */}
      <OfficeTaskDispatchDrawer
        isOpen={isDispatchDrawerOpen}
        onClose={() => setIsDispatchDrawerOpen(false)}
        companyId={companyId}
        agents={data?.agents ?? []}
        initialAssigneeRole={dispatchAssigneeRole}
        onTaskDispatched={() => {
          manualRefresh()
          loadOverview()
        }}
        onOpenTasks={handleOpenTaskBoard}
      />

      {/* Modal chi tiết bàn làm việc của Agent */}
      <OfficeAgentDeskModal
        isOpen={isDeskModalOpen}
        onClose={() => setIsDeskModalOpen(false)}
        companyId={companyId}
        role={selectedRole}
        vacantRoom={sceneAgents.some(agent => agent.role === selectedRole) ? undefined : allRooms.find(room => room.role === selectedRole)}
        onOpenDispatchWithRole={(role) => handleOpenDispatch(role)}
        onOpenChat={handleOpenChat}
      />
    </div>
  )
}
