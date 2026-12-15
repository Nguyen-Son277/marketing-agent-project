/**
 * Source invariants for the Settings screen and shared modal dialogs.
 *
 * Ensures native browser dialogs (`window.confirm`/`window.alert`) never creep
 * back in, modal forms remain hidden until explicitly opened, and key-usage
 * mode wiring stays consistent with i18n catalogs.
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const read = (path: string): string =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

const settings = read('../src/screens/SettingsScreen.tsx')
const ui = read('../src/components/ui.tsx')
const dialogSource = read('../src/components/Dialog.tsx')
/** Settings i18n catalogs loaded once for shared catalog assertions. */
const vi = read('../../../packages/i18n/src/catalogs/vi/settings.ts')
const en = read('../../../packages/i18n/src/catalogs/en/settings.ts')

describe('Settings screen uses shared dialogs instead of browser dialogs', () => {
  it('never calls window.confirm or window.alert', () => {
    expect(settings).not.toContain('window.confirm(')
    expect(settings).not.toContain('window.alert(')
  })

  it('uses the shared Dialog component', () => {
    expect(settings).toMatch(/from ["']\.\.\/components\/Dialog\.tsx["']/)
    expect(settings).toMatch(/<Dialog/)
  })
})

describe('shared Dialog component', () => {
  it('uses the native <dialog> element for Esc, backdrop, and focus trapping', () => {
    expect(dialogSource).toMatch(/<dialog/)
  })

  it('checks dialog.open before calling showModal', () => {
    expect(dialogSource).toMatch(/!dialog\.open\)\s*dialog\.showModal\(\)/)
  })

  it('locks background body scroll while open and restores it on close', () => {
    expect(dialogSource).toMatch(/document\.body\.style\.overflow\s*=\s*'hidden'/)
    expect(dialogSource).toMatch(/document\.body\.style\.overflow\s*=\s*previousOverflow/)
  })

  it('connects the heading to the dialog via aria-labelledby', () => {
    expect(dialogSource).toMatch(/aria-labelledby=\{titleId\}/)
    expect(dialogSource).toMatch(/id=\{titleId\}/)
  })

  it('listens to the native close event to handle Esc dismissal', () => {
    expect(dialogSource).toMatch(/onClose=\{onClose\}/)
  })
})

describe('no hardcoded Vietnamese formatting helpers remain', () => {
  it('ui.tsx does not contain tienUsd / soNguyen / thoiDiem', () => {
    for (const name of ['tienUsd', 'soNguyen', 'thoiDiem']) {
      expect(ui, `ui.tsx still contains ${name}`).not.toContain(name)
    }
  })
})

describe('Providers section layout', () => {
  it('keeps the provider form inside a Dialog instead of rendering it inline', () => {
    const providersSection = settings.slice(
      settings.indexOf('function ProvidersSection'),
      settings.indexOf('function ProviderKeysSection'),
    )
    expect(providersSection.length).toBeGreaterThan(0)
    expect(providersSection).toMatch(/<Dialog/)
    expect(providersSection).toMatch(/closeDialog|onClose/)
  })
})

describe('provider API key usage mode', () => {
  const providers = settings.slice(settings.indexOf('function ProvidersSection'), settings.indexOf('function ProviderKeysSection'))
  const keys = settings.slice(settings.indexOf('function ProviderKeysSection'), settings.indexOf('function ModelsSection'))

  it('defaults to failover, loads existing mode on edit, and resets on clear', () => {
    expect(providers).toContain('keyUsageMode')
    expect(providers).toContain("'failover'")
    const load = providers.slice(providers.indexOf('function openEdit'), providers.indexOf('function openCreate'))
    expect(load).toContain('setKeyUsageMode(provider.keyUsageMode)')
    const reset = providers.slice(providers.indexOf('function resetForm'), providers.indexOf('function closeDialog'))
    expect(reset).toContain("setKeyUsageMode('failover')")
  })

  it('renders a labeled select with both modes inside the create/edit dialog', () => {
    const start = providers.indexOf('<Dialog\n')
    const end = providers.indexOf('</Dialog>', start)
    const select = providers.indexOf('value={keyUsageMode}')
    expect(select).toBeGreaterThan(start)
    expect(select).toBeLessThan(end)
    const dialog = providers.slice(start, end)
    expect(dialog).toMatch(/t\(["']settings\.providers\.keyUsageMode\.label["']\)/)
    expect(dialog).toContain('failover')
    expect(dialog).toContain('round_robin')
    expect(dialog).toContain('setKeyUsageMode(value)')
  })

  it('sends keyUsageMode in both create and update requests', () => {
    const save = providers.slice(providers.indexOf('async function save'), providers.indexOf('async function testProvider'))
    const update = save.slice(save.indexOf('await api.updateProvider'), save.indexOf('await api.createProvider'))
    const create = save.slice(save.indexOf('await api.createProvider'), save.indexOf('closeDialog()'))
    expect(update).toMatch(/\n\s*keyUsageMode,/)
    expect(create).toMatch(/\n\s*keyUsageMode,/)
  })

  it('displays key usage mode, rotation cycle, and rate-limit guidance in the keys panel', () => {
    expect(keys).toContain('t(KEY_USAGE_MODE_LABEL[provider.keyUsageMode])')
    for (const key of ['label', 'hint', 'rateLimitNote']) {
      expect(keys).toMatch(new RegExp(`t\\(["']settings\\.providers\\.keyUsageMode\\.${key}["']\\)`))
      expect(providers).toMatch(new RegExp(`t\\(["']settings\\.providers\\.keyUsageMode\\.${key}["']\\)`))
    }
  })

  it('translates both locales and removes outdated failover-only guidance', () => {
    for (const catalog of [vi, en]) {
      for (const key of ['label', 'failover', 'roundRobin', 'hint', 'rateLimitNote']) {
        expect(catalog).toContain(`'settings.providers.keyUsageMode.${key}'`)
      }
    }
    expect(vi).toContain('sau mỗi 3 lần gọi model')
    expect(en).toContain('after every 3 model calls')
    expect(vi).toContain('số lần gọi này cố định, không chỉnh được')
    expect(en).toContain('this call count is fixed and cannot be changed')
    expect(vi).toContain('tài khoản hoặc dự án')
    expect(en).toContain('account or project')
    expect(vi).toContain('không đảm bảo tránh')
    expect(en).toContain('does not guarantee avoiding')
    expect(vi).not.toContain('Hệ thống thử lần lượt theo thứ tự; khoá lỗi thì tự dùng khoá kế tiếp.')
    expect(en).not.toContain('They are tried in order; when a key fails the next one is used automatically.')
  })
})

describe('no dead fetch-model catalog keys remain', () => {
  it('has no settings.providers.fetch.* entries', () => {
    expect(vi).not.toMatch(/^\s*'settings\.providers\.fetch\./m)
    expect(en).not.toMatch(/^\s*'settings\.providers\.fetch\./m)
  })

  it('uses a single key set for fetching models', () => {
    expect(vi).toMatch(/'settings\.models\.fetch\.open'/)
    expect(en).toMatch(/'settings\.models\.fetch\.open'/)
  })
})

describe('Integrations section uses OAuth and structured forms', () => {
  const integrations = settings.slice(settings.indexOf('function IntegrationsSection'), settings.indexOf('function LimitsSection'))

  it('starts closed and exposes an add button', () => {
    expect(integrations).toContain('[addModalOpen, setAddModalOpen] = useState(false)')
    expect(integrations).toContain('setAddModalOpen(true)')
    expect(integrations).toMatch(/t\(["']settings\.integrations\.add["']\)/)
  })

  it('renders structured fields inside Dialog with no raw JSON input', () => {
    const start = integrations.indexOf('<Dialog\n')
    const end = integrations.indexOf('</Dialog>', start)
    expect(start).toBeGreaterThan(-1)
    expect(end).toBeGreaterThan(start)
    for (const field of ['value={kind}', 'value={name}', 'value={firecrawlKey}', 'value={clientId}']) {
      const position = integrations.indexOf(field)
      expect(position, field).toBeGreaterThan(start)
      expect(position, field).toBeLessThan(end)
    }
    expect(integrations).not.toContain('configJson')
  })

  it('clears secret fields on reset and close', () => {
    const reset = integrations.slice(integrations.indexOf('function reset'), integrations.indexOf('function close'))
    expect(reset).toContain("setKind('firecrawl')")
    expect(reset).toContain("setName('')")
    expect(reset).toContain("setFirecrawlKey('')")
    expect(reset).toContain("setFirecrawlUrl('')")
    expect(reset).toContain('setSaveError(null)')
    expect(integrations.slice(integrations.indexOf('function close'), integrations.indexOf('function changeKind'))).toContain('reset()')
  })

  it('provides dedicated branches for Firecrawl, SMTP, and OAuth', () => {
    expect(integrations).toContain("kind === 'firecrawl' ? (")
    expect(integrations).toContain("kind === 'email-smtp'")
    expect(integrations).toContain('oauthAppName')
    expect(integrations).toContain('buildFirecrawlConfig')
  })

  it('saves OAuth/form integrations and supports testing connections', () => {
    const save = integrations.slice(integrations.indexOf('async function save'), integrations.indexOf('async function test'))
    expect(save).toContain('saveOAuthApp')
    expect(save).toContain('await persist')
    expect(integrations).toContain('await api.testIntegration(companyId, integration.id)')
    expect(integrations).toMatch(/t\(["']settings\.integrations\.test["']\)/)
  })

  it('deletes integrations via the shared ConfirmDialog', () => {
    expect(integrations).toContain('<ConfirmDialog')
    expect(integrations).not.toContain('window.confirm')
  })
})

describe('Models section: manual creation form lives inside a Dialog', () => {
  const modelsSection = settings.slice(settings.indexOf('function ModelsSection'))

  it('places the form between <Dialog> tags rather than inline', () => {
    const openIdx = modelsSection.indexOf('<Dialog\n')
    expect(openIdx, 'missing <Dialog> wrapping the manual model form').toBeGreaterThan(-1)

    const modelIdInputIdx = modelsSection.indexOf('settings.models.form.modelIdPlaceholder')
    expect(modelIdInputIdx, 'missing model ID input').toBeGreaterThan(openIdx)

    const closeIdx = modelsSection.indexOf('</Dialog>', openIdx)
    expect(closeIdx).toBeGreaterThan(modelIdInputIdx)
  })

  it('provides a dedicated button translation key for opening the add-model dialog', () => {
    expect(settings).toMatch(/t\(["']settings\.models\.add["']\)/)
    expect(settings).toMatch(/["']settings\.models\.add["']/)
    expect(vi).toMatch(/'settings\.models\.add'/)
    expect(en).toMatch(/'settings\.models\.add'/)
  })

  it('resets the model form on both open and close', () => {
    expect(modelsSection).toMatch(/function openAddModelDialog\(\): void \{/)
    expect(modelsSection).toMatch(/function closeAddModelDialog\(\): void \{/)
    const closeBody = modelsSection.slice(
      modelsSection.indexOf('function closeAddModelDialog'),
      modelsSection.indexOf('function openAddModelDialog'),
    )
    expect(closeBody).toMatch(/resetModelForm\(\)/)
    const openBody = modelsSection.slice(modelsSection.indexOf('function openAddModelDialog'))
    expect(openBody.slice(0, 200)).toMatch(/resetModelForm\(\)/)
  })

  it('closes the dialog after saving successfully', () => {
    const saveBody = modelsSection.slice(modelsSection.indexOf('async function saveModel()'), modelsSection.indexOf('async function deleteModel()'))
    expect(saveBody).toMatch(/closeAddModelDialog\(\)/)
  })

  it('shows form validation errors inside the dialog and reports delete errors via notifications', () => {
    const firstDialogIdx = modelsSection.indexOf('<Dialog')
    expect(firstDialogIdx).toBeGreaterThan(-1)
    const headerArea = modelsSection.slice(0, firstDialogIdx)

    expect(headerArea).not.toMatch(/\{deleteError \? \(/)
    expect(modelsSection).toMatch(/begin\(["']model\.delete["']\)/)
    expect(modelsSection).toMatch(/finish\(["']error["']\)/)
    expect(headerArea).not.toMatch(/\{saveError \? \(/)
    expect(modelsSection).toMatch(/\{saveError \? <Alert tone="error">/)
  })
})
