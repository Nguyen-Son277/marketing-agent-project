import { memo, type ReactNode } from 'react'
import { useI18n } from '../../lib/i18n.tsx'
import { OFFICE_FILTER_STATUSES, type OfficeFilterStatus } from './office-roles.ts'

/** Available visual modes inside the AI Office screen (`#/van-phong`). */
export type OfficeViewMode = 'workflow' | 'campus' | 'floorplan'

interface OfficeViewportControlsProps {
  readonly zoom: number
  readonly onZoomIn: () => void
  readonly onZoomOut: () => void
  readonly onResetView: () => void
  readonly viewMode: OfficeViewMode
  readonly onViewModeChange: (mode: OfficeViewMode) => void
  readonly filterStatus: OfficeFilterStatus
  readonly onFilterChange: (status: OfficeFilterStatus) => void
}

export const OfficeViewportControls = memo(function OfficeViewportControls({
  zoom,
  onZoomIn,
  onZoomOut,
  onResetView,
  viewMode,
  onViewModeChange,
  filterStatus,
  onFilterChange,
}: OfficeViewportControlsProps): ReactNode {
  const { t } = useI18n()

  return (
    <>
      {/* Toggle view mode (Live Workflow vs 3D Campus vs 2D Floor Plan) */}
      <div className="office-mode-switch">
        <button
          type="button"
          className={`office-mode-switch__btn ${viewMode === 'workflow' ? 'office-mode-switch__btn--active' : ''}`}
          onClick={() => onViewModeChange('workflow')}
          title={t('office.actions.workflowView')}
        >
          🔀 {t('office.actions.workflowView')}
        </button>
        <button
          type="button"
          className={`office-mode-switch__btn ${viewMode === 'campus' ? 'office-mode-switch__btn--active' : ''}`}
          onClick={() => onViewModeChange('campus')}
          title={t('office.actions.campusView')}
        >
          🏰 {t('office.actions.campusView')}
        </button>
        <button
          type="button"
          className={`office-mode-switch__btn ${viewMode === 'floorplan' ? 'office-mode-switch__btn--active' : ''}`}
          onClick={() => onViewModeChange('floorplan')}
          title={t('office.actions.floorPlan')}
        >
          📐 {t('office.actions.floorPlan')}
        </button>

        {/* Status filter */}
        <select
          value={filterStatus}
          onChange={(e) => onFilterChange(e.target.value as OfficeFilterStatus)}
          aria-label={t('office.actions.filterAll')}
          className="office-mode-switch__filter"
        >
          <option value="all">{t('office.actions.filterAll')}</option>
          {OFFICE_FILTER_STATUSES.map((status) => (
            <option key={status} value={status}>
              {t(`office.status.${status}` as never)}
            </option>
          ))}
        </select>
      </div>

      {/* Zoom In, Zoom Out, Reset Campus View controls (hidden in workflow mode which uses its own n8n dock) */}
      {viewMode !== 'workflow' ? (
        <div className="office-controls">
          <button
            type="button"
            className="office-btn-icon"
            onClick={onZoomIn}
            title={t('office.actions.zoomIn')}
          >
            ＋
          </button>
          <button
            type="button"
            className="office-btn-icon"
            onClick={onZoomOut}
            title={t('office.actions.zoomOut')}
          >
            －
          </button>
          <button
            type="button"
            className="office-btn-icon"
            onClick={onResetView}
            title={`${t('office.actions.resetView')} (${Math.round(zoom * 100)}%)`}
          >
            ⟲
          </button>
        </div>
      ) : null}
    </>
  )
})
