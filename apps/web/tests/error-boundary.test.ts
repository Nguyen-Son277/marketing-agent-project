/**
 * Production resilience checks: ErrorBoundary state derivation, App wiring,
 * bilingual i18n coverage, and production sourcemap defaults.
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { ErrorBoundaryInner } from '../src/components/ErrorBoundary.tsx'

const read = (path: string): string =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

describe('ErrorBoundary and production frontend hardening', () => {
  it('captures uncaught render errors in ErrorBoundaryInner state', () => {
    const boom = new Error('WebGL context lost')
    expect(ErrorBoundaryInner.getDerivedStateFromError(boom)).toEqual({ error: boom })
  })

  it('wraps App content in ErrorBoundary and defines VI/EN recovery strings', () => {
    const app = read('../src/App.tsx')
    expect(app).toContain('<ErrorBoundary>')
    for (const catalog of ['vi', 'en']) {
      const text = read(`../../../packages/i18n/src/catalogs/${catalog}.ts`)
      for (const key of [
        'common.errorBoundaryTitle',
        'common.errorBoundaryDescription',
        'common.errorBoundaryReload',
        'common.errorBoundaryHome',
      ]) {
        expect(text, `${catalog} missing ${key}`).toContain(`'${key}'`)
      }
    }
  })

  it('keeps production sourcemaps opt-in via VITE_SOURCEMAP', () => {
    const viteCfg = read('../vite.config.ts')
    expect(viteCfg).toContain("process.env.VITE_SOURCEMAP === 'true'")
  })
})
