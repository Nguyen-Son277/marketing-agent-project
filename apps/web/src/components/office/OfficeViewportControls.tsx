import { memo, type ReactNode } from 'react'
import { useI18n } from '../../lib/i18n.tsx'
import { OFFICE_FILTER_STATUSES, type OfficeFilterStatus } from './office-roles.ts'

interface OfficeViewportControlsProps {
  readonly zoom: number
  readonly onZoomIn: () => void
  readonly onZoomOut: () => void
  readonly onResetView: () => void
  readonly viewMode: 'campus' | 'floorplan'
  readonly onViewModeChange: (mode: 'campus' | 'floorplan') => void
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
      {/* Chuyển đổi chế độ xem (3D Campus vs 2D Floor Plan) */}
      <div className="office-mode-switch">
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

        {/* Lọc trạng thái */}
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

      {/* Cụm nút Zoom In, Zoom Out, Reset Campus View */}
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
    </>
  )
})
