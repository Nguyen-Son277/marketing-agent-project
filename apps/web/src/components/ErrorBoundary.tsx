/**
 * Top-level React ErrorBoundary providing a theme-aware recovery screen when a
 * descendant component throws during render (for example a WebGL failure in 3D AI Office).
 */
import { Component, type ErrorInfo, type ReactNode } from 'react'
import { useI18n } from '../lib/i18n.tsx'
import { navigateTo } from '../lib/router.ts'
import { Logo } from './Logo.tsx'

export interface ErrorBoundaryCopy {
  readonly title: string
  readonly description: string
  readonly reloadLabel: string
  readonly homeLabel: string
}

interface InnerProps {
  readonly children: ReactNode
  readonly copy: ErrorBoundaryCopy
}

interface InnerState {
  readonly error: Error | null
}

/** Class-based React error boundary capturing uncaught render exceptions. */
export class ErrorBoundaryInner extends Component<InnerProps, InnerState> {
  override state: InnerState = { error: null }

  static getDerivedStateFromError(error: Error): InnerState {
    return { error }
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error('[ErrorBoundary] Uncaught render error:', error, info.componentStack)
  }

  private handleGoHome = (): void => {
    if (typeof window !== 'undefined') {
      navigateTo('/bang-dieu-khien', { skipLeaveGuard: true })
    }
    this.setState({ error: null })
  }

  private handleReload = (): void => {
    if (typeof window !== 'undefined') {
      window.location.reload()
    }
  }

  override render(): ReactNode {
    const { error } = this.state
    const { children, copy } = this.props
    if (!error) return children

    return (
      <div className="dang-nhap" role="alert">
        <div className="dang-nhap__hop">
          <div className="dang-nhap__logo">
            <Logo size={48} />
          </div>
          <h1 className="dang-nhap__tieude">{copy.title}</h1>
          <p className="mo">{copy.description}</p>
          {error.message ? (
            <pre className="thong-bao thong-bao--loi" style={{ whiteSpace: 'pre-wrap', textAlign: 'left', margin: '12px 0' }}>
              {error.message}
            </pre>
          ) : null}
          <div style={{ display: 'flex', gap: '8px', justifyContent: 'center', flexWrap: 'wrap', marginTop: '16px' }}>
            <button type="button" className="nut nut--chinh" onClick={this.handleReload}>
              {copy.reloadLabel}
            </button>
            <button type="button" className="nut" onClick={this.handleGoHome}>
              {copy.homeLabel}
            </button>
          </div>
        </div>
      </div>
    )
  }
}

/** Localized application error boundary wrapper. */
export function ErrorBoundary({ children }: { readonly children: ReactNode }): ReactNode {
  const { t } = useI18n()
  return (
    <ErrorBoundaryInner
      copy={{
        title: t('common.errorBoundaryTitle'),
        description: t('common.errorBoundaryDescription'),
        reloadLabel: t('common.errorBoundaryReload'),
        homeLabel: t('common.errorBoundaryHome'),
      }}
    >
      {children}
    </ErrorBoundaryInner>
  )
}
