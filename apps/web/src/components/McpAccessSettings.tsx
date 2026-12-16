/**
 * Inbound MCP Server & External Agent Skill management panel for the Settings screen.
 *
 * Exposes:
 *  - Company-scoped Streamable HTTP MCP endpoint, supported protocol versions,
 *    23-tool catalog preview, and live `initialize` + `tools/list` connection tester.
 *  - Scoped MCP Access Token lifecycle management (create with one-time plaintext reveal,
 *    preset scopes, optional expiry, revoke, and delete — restricted to owner/admin).
 *  - Ready-to-copy client configuration snippets (Claude Code, Antigravity, OpenAI Codex,
 *    Claude Desktop, Hermes/Generic) and downloadable MCP Skill (`SKILL.md` / `.zip`).
 *  - Outbound MCP Servers slot passed in from `SettingsScreen`.
 */
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import {
  MCP_ACCESS_SCOPES,
  type McpAccessScope,
  type McpAccessTokenView,
  type McpSetupResponse,
  type McpSetupToolView,
} from '@marketing-agent/shared'
import type { MessageKey } from '@marketing-agent/i18n'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { ConfirmDialog } from './Dialog.tsx'
import { useSettingsTabActive } from './SettingsTabs.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  FormField,
  LoadingSpinner,
  TextInput,
} from './ui.tsx'

const READ_ONLY_SCOPES: readonly McpAccessScope[] = ['kb:read', 'tasks:read']

const SCOPE_LABEL_KEY: Readonly<Record<McpAccessScope, MessageKey>> = {
  'kb:read': 'settings.mcp.scope.kbRead',
  'kb:write': 'settings.mcp.scope.kbWrite',
  'leader:chat': 'settings.mcp.scope.leaderChat',
  'tasks:read': 'settings.mcp.scope.tasksRead',
  'tasks:manage': 'settings.mcp.scope.tasksManage',
}

const GROUP_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  knowledge: 'settings.mcp.group.knowledge',
  leader: 'settings.mcp.group.leader',
  office: 'settings.mcp.group.office',
  tasks: 'settings.mcp.group.tasks',
  channels: 'settings.mcp.group.channels',
}

const GROUP_ORDER = ['knowledge', 'leader', 'office', 'tasks', 'channels'] as const

const TOKEN_PLACEHOLDER = '<YOUR_MCP_TOKEN>'

async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch {
    // Fallback below when Clipboard API is unavailable or blocked.
  }
  try {
    const area = document.createElement('textarea')
    area.value = text
    area.style.position = 'fixed'
    area.style.opacity = '0'
    document.body.appendChild(area)
    area.select()
    const ok = document.execCommand('copy')
    document.body.removeChild(area)
    return ok
  } catch {
    return false
  }
}

function tokenStatus(token: McpAccessTokenView): 'active' | 'revoked' | 'expired' {
  if (token.revokedAt) return 'revoked'
  if (token.expiresAt && Date.parse(token.expiresAt) <= Date.now()) return 'expired'
  return 'active'
}

/** Settings tab panel unifying Inbound MCP Server, Access Tokens, Agent Skill, and Outbound MCP. */
export function McpAccessSettings({
  companyId,
  canManage,
  outboundSection,
}: {
  companyId: string
  canManage: boolean
  outboundSection?: ReactNode
}): ReactNode {
  const tabActive = useSettingsTabActive()
  const { t, formatDateTime, formatNumber } = useI18n()

  const [setup, setSetup] = useState<McpSetupResponse | null>(null)
  const [tokens, setTokens] = useState<readonly McpAccessTokenView[]>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  // Create-token form state
  const [tokenName, setTokenName] = useState('')
  const [selectedScopes, setSelectedScopes] = useState<readonly McpAccessScope[]>([...MCP_ACCESS_SCOPES])
  const [expiresInDays, setExpiresInDays] = useState('')
  const [creating, setCreating] = useState(false)
  const [createError, setCreateError] = useState<string | null>(null)
  const [createdPlainToken, setCreatedPlainToken] = useState<string | null>(null)

  // Revoke / delete confirmation state
  const [tokenToRevoke, setTokenToRevoke] = useState<McpAccessTokenView | null>(null)
  const [tokenToDelete, setTokenToDelete] = useState<McpAccessTokenView | null>(null)
  const [mutatingToken, setMutatingToken] = useState(false)

  // Setup UI toggles & copy feedback
  const [showTools, setShowTools] = useState(false)
  const [selectedClientId, setSelectedClientId] = useState<string>('claude-code')
  const [showSkillPreview, setShowSkillPreview] = useState(false)
  const [copiedId, setCopiedId] = useState<string | null>(null)

  // Live MCP handshake test state
  const [testToken, setTestToken] = useState('')
  const [testingMcp, setTestingMcp] = useState(false)
  const [testResult, setTestResult] = useState<{ tone: 'success' | 'error'; text: string } | null>(null)

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  useEffect(() => {
    setCreatedPlainToken(null)
    setTestResult(null)
    setTestToken('')
  }, [companyId])

  useEffect(() => {
    if (!tabActive) return
    let cancelled = false
    setLoading(true)
    setError(null)
    Promise.all([api.mcpSetup(companyId), api.mcpTokens(companyId)])
      .then(([setupRes, tokensRes]) => {
        if (cancelled) return
        setSetup(setupRes)
        setTokens(tokensRes.tokens)
        if (setupRes.clientConfigs.length > 0) {
          setSelectedClientId((current) =>
            setupRes.clientConfigs.some((item) => item.id === current)
              ? current
              : setupRes.clientConfigs[0]!.id,
          )
        }
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(
          cause instanceof ApiError
            ? cause
            : new ApiError(0, 'network', t('common.cannotConnectServer')),
        )
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, tabActive, t])

  const flashCopy = useCallback(async (id: string, value: string): Promise<void> => {
    const ok = await copyText(value)
    if (!ok) return
    setCopiedId(id)
    window.setTimeout(() => {
      setCopiedId((current) => (current === id ? null : current))
    }, 1_800)
  }, [])

  function toggleScope(scope: McpAccessScope): void {
    setSelectedScopes((current) =>
      current.includes(scope)
        ? current.filter((item) => item !== scope)
        : [...current, scope],
    )
  }

  async function handleCreateToken(): Promise<void> {
    setCreateError(null)
    const trimmedName = tokenName.trim()
    if (!trimmedName) {
      setCreateError(t('settings.mcp.tokens.needName'))
      return
    }
    if (selectedScopes.length === 0) {
      setCreateError(t('settings.mcp.tokens.needScope'))
      return
    }
    const parsedDays = expiresInDays.trim().length > 0 ? Number(expiresInDays.trim()) : null
    if (parsedDays !== null && (!Number.isInteger(parsedDays) || parsedDays < 1 || parsedDays > 3650)) {
      setCreateError(t('settings.mcp.tokens.expiryPlaceholder'))
      return
    }
    setCreating(true)
    try {
      const result = await api.createMcpToken(companyId, {
        name: trimmedName,
        scopes: selectedScopes,
        expiresInDays: parsedDays,
      })
      setCreatedPlainToken(result.plainToken)
      setTestToken(result.plainToken)
      setTokenName('')
      setExpiresInDays('')
      reload()
    } catch (cause) {
      setCreateError(
        cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      )
    } finally {
      setCreating(false)
    }
  }

  async function confirmRevoke(): Promise<void> {
    if (!tokenToRevoke) return
    setMutatingToken(true)
    try {
      await api.revokeMcpToken(companyId, tokenToRevoke.id)
      reload()
    } finally {
      setMutatingToken(false)
      setTokenToRevoke(null)
    }
  }

  async function confirmDelete(): Promise<void> {
    if (!tokenToDelete) return
    setMutatingToken(true)
    try {
      await api.deleteMcpToken(companyId, tokenToDelete.id)
      reload()
    } finally {
      setMutatingToken(false)
      setTokenToDelete(null)
    }
  }

  async function runLiveTest(): Promise<void> {
    const token = testToken.trim()
    if (!token) {
      setTestResult({ tone: 'error', text: t('settings.mcp.endpoint.testNeedToken') })
      return
    }
    setTestingMcp(true)
    setTestResult(null)
    try {
      const res = await api.probeInboundMcp(companyId, token)
      if (res.ok) {
        setTestResult({
          tone: 'success',
          text: t('settings.mcp.endpoint.testSuccess', {
            protocol: res.protocolVersion ?? '2025-03-26',
            count: formatNumber(res.toolCount ?? 0),
          }),
        })
        reload()
      } else {
        setTestResult({
          tone: 'error',
          text: t('settings.mcp.endpoint.testFailed', {
            message: res.message ?? 'Unauthorized',
          }),
        })
      }
    } catch (cause) {
      setTestResult({
        tone: 'error',
        text: t('settings.mcp.endpoint.testFailed', {
          message: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
        }),
      })
    } finally {
      setTestingMcp(false)
    }
  }

  const groupedTools = useMemo(() => {
    const groups = new Map<string, McpSetupToolView[]>()
    for (const tool of setup?.tools ?? []) {
      const list = groups.get(tool.group) ?? []
      list.push(tool)
      groups.set(tool.group, list)
    }
    return GROUP_ORDER.filter((group) => (groups.get(group)?.length ?? 0) > 0).map((group) => ({
      group,
      tools: groups.get(group) ?? [],
    }))
  }, [setup])

  const activeClient = useMemo(() => {
    const list = setup?.clientConfigs ?? []
    return list.find((item) => item.id === selectedClientId) ?? list[0] ?? null
  }, [setup, selectedClientId])

  const renderedClientConfig = useMemo(() => {
    if (!activeClient) return ''
    return createdPlainToken
      ? activeClient.config.replaceAll(TOKEN_PLACEHOLDER, createdPlainToken)
      : activeClient.config
  }, [activeClient, createdPlainToken])

  if (loading && !setup) {
    return (
      <Card title={t('settings.mcp.endpoint.title')} subtitle={t('settings.mcp.endpoint.subtitle')}>
        <LoadingSpinner label={t('common.loading')} />
      </Card>
    )
  }

  if (error && !setup) {
    return (
      <Card title={t('settings.mcp.endpoint.title')} subtitle={t('settings.mcp.endpoint.subtitle')}>
        <Alert tone="error">{error.message}</Alert>
        <div style={{ marginTop: 10 }}>
          <Button variant="secondary" small onClick={reload}>
            {t('common.retry')}
          </Button>
        </div>
      </Card>
    )
  }

  return (
    <div className="cot" style={{ gap: 16 }}>
      {/* 1. Inbound MCP Endpoint + Tool Catalog + Live Connection Tester */}
      <Card
        title={t('settings.mcp.endpoint.title')}
        subtitle={t('settings.mcp.endpoint.subtitle')}
      >
        {setup ? (
          <div className="cot" style={{ gap: 14 }}>
            <div>
              <div className="nhan" style={{ marginBottom: 4 }}>
                {t('settings.mcp.endpoint.urlLabel')}
              </div>
              <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
                <code
                  style={{
                    flex: '1 1 320px',
                    padding: '8px 12px',
                    borderRadius: 6,
                    background: 'var(--mau-code-nen)',
                    border: '1px solid var(--mau-vien)',
                    color: 'var(--mau-chu)',
                    fontFamily: 'var(--font-mono)',
                    fontSize: 13,
                    overflowWrap: 'anywhere',
                  }}
                >
                  {setup.endpointUrl}
                </code>
                <Button
                  variant="secondary"
                  small
                  onClick={() => void flashCopy('endpoint-url', setup.endpointUrl)}
                >
                  {copiedId === 'endpoint-url' ? t('settings.mcp.copied') : t('settings.mcp.copy')}
                </Button>
              </div>
            </div>

            <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
              <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                {t('settings.mcp.endpoint.protocolLabel')}:
              </span>
              {setup.protocolVersions.map((ver) => (
                <Badge key={ver} tone="primary">
                  Streamable HTTP {ver}
                </Badge>
              ))}
              <Badge tone="success">
                {t('settings.mcp.endpoint.toolsSummary', {
                  count: formatNumber(setup.toolCount),
                })}
              </Badge>
              <Button
                variant="secondary"
                small
                onClick={() => setShowTools((prev) => !prev)}
              >
                {showTools
                  ? t('settings.mcp.endpoint.hideTools')
                  : t('settings.mcp.endpoint.showTools', {
                      count: formatNumber(setup.toolCount),
                    })}
              </Button>
            </div>

            {showTools ? (
              <div
                className="cot"
                style={{
                  gap: 12,
                  padding: 12,
                  borderRadius: 8,
                  border: '1px solid var(--mau-vien)',
                  background: 'var(--mau-nen-phu)',
                }}
              >
                {groupedTools.map(({ group, tools }) => (
                  <div key={group} className="cot" style={{ gap: 6 }}>
                    <strong style={{ fontSize: 13 }}>
                      {GROUP_LABEL_KEY[group] ? t(GROUP_LABEL_KEY[group]) : group} ({tools.length})
                    </strong>
                    <div
                      style={{
                        display: 'grid',
                        gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))',
                        gap: 8,
                      }}
                    >
                      {tools.map((tool) => (
                        <div
                          key={tool.name}
                          style={{
                            padding: '8px 10px',
                            borderRadius: 6,
                            border: '1px solid var(--mau-vien)',
                            background: 'var(--mau-be-mat)',
                          }}
                        >
                          <div
                            className="hang"
                            style={{ justifyContent: 'space-between', gap: 6, flexWrap: 'wrap' }}
                          >
                            <code style={{ fontFamily: 'var(--font-mono)', fontSize: 12, fontWeight: 600 }}>
                              {tool.name}
                            </code>
                            <Badge tone={tool.readOnly ? 'muted' : 'warning'}>{tool.scope}</Badge>
                          </div>
                          <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 4 }}>
                            {tool.description}
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                ))}
              </div>
            ) : null}

            {/* Live MCP handshake probe */}
            <div
              style={{
                padding: 12,
                borderRadius: 8,
                border: '1px solid var(--mau-vien)',
                background: 'var(--mau-nen-phu)',
              }}
            >
              <div className="nhan" style={{ marginBottom: 6 }}>
                {t('settings.mcp.endpoint.testTitle')}
              </div>
              <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
                <div style={{ flex: '1 1 280px' }}>
                  <TextInput
                    type="password"
                    value={testToken}
                    onChange={setTestToken}
                    placeholder={t('settings.mcp.endpoint.testPlaceholder')}
                  />
                </div>
                <Button
                  variant="secondary"
                  small
                  loading={testingMcp}
                  onClick={() => void runLiveTest()}
                >
                  {t('settings.mcp.endpoint.testButton')}
                </Button>
              </div>
              {testResult ? (
                <div style={{ marginTop: 8 }}>
                  <Alert tone={testResult.tone}>{testResult.text}</Alert>
                </div>
              ) : null}
            </div>
          </div>
        ) : null}
      </Card>

      {/* 2. Access Tokens Management */}
      <Card
        title={t('settings.mcp.tokens.title')}
        subtitle={t('settings.mcp.tokens.subtitle')}
      >
        <div className="cot" style={{ gap: 14 }}>
          {!canManage ? (
            <Alert tone="info">{t('settings.mcp.tokens.readOnlyNotice')}</Alert>
          ) : (
            <div
              className="cot"
              style={{
                gap: 10,
                padding: 12,
                borderRadius: 8,
                border: '1px solid var(--mau-vien)',
                background: 'var(--mau-nen-phu)',
              }}
            >
              <div className="luoi luoi--2">
                <FormField label={t('settings.mcp.tokens.nameLabel')}>
                  <TextInput
                    value={tokenName}
                    onChange={setTokenName}
                    placeholder={t('settings.mcp.tokens.namePlaceholder')}
                    disabled={creating}
                  />
                </FormField>
                <FormField label={t('settings.mcp.tokens.expiryLabel')}>
                  <TextInput
                    value={expiresInDays}
                    onChange={setExpiresInDays}
                    placeholder={t('settings.mcp.tokens.expiryPlaceholder')}
                    disabled={creating}
                  />
                </FormField>
              </div>

              <div>
                <div
                  className="hang"
                  style={{ justifyContent: 'space-between', alignItems: 'center', marginBottom: 6, flexWrap: 'wrap', gap: 8 }}
                >
                  <span className="nhan">{t('settings.mcp.tokens.scopesLabel')}</span>
                  <div className="hang" style={{ gap: 6 }}>
                    <Button
                      variant="secondary"
                      small
                      disabled={creating}
                      onClick={() => setSelectedScopes([...MCP_ACCESS_SCOPES])}
                    >
                      {t('settings.mcp.tokens.presetFull')}
                    </Button>
                    <Button
                      variant="secondary"
                      small
                      disabled={creating}
                      onClick={() => setSelectedScopes([...READ_ONLY_SCOPES])}
                    >
                      {t('settings.mcp.tokens.presetReadOnly')}
                    </Button>
                  </div>
                </div>
                <div
                  style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))',
                    gap: 6,
                  }}
                >
                  {MCP_ACCESS_SCOPES.map((scope) => (
                    <label
                      key={scope}
                      className="hang"
                      style={{
                        gap: 8,
                        fontSize: 13,
                        padding: '6px 8px',
                        borderRadius: 6,
                        border: '1px solid var(--mau-vien)',
                        background: 'var(--mau-be-mat)',
                        cursor: 'pointer',
                      }}
                    >
                      <input
                        type="checkbox"
                        checked={selectedScopes.includes(scope)}
                        disabled={creating}
                        onChange={() => toggleScope(scope)}
                      />
                      <span>{t(SCOPE_LABEL_KEY[scope])}</span>
                    </label>
                  ))}
                </div>
              </div>

              {createError ? <Alert tone="error">{createError}</Alert> : null}

              <div className="hang">
                <Button small loading={creating} onClick={() => void handleCreateToken()}>
                  {t('settings.mcp.tokens.createButton')}
                </Button>
              </div>
            </div>
          )}

          {createdPlainToken ? (
            <Alert tone="success">
              <div className="cot" style={{ gap: 8 }}>
                <strong>{t('settings.mcp.tokens.createdBannerTitle')}</strong>
                <span style={{ fontSize: 13 }}>{t('settings.mcp.tokens.createdBannerBody')}</span>
                <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
                  <code
                    style={{
                      flex: '1 1 280px',
                      padding: '8px 10px',
                      borderRadius: 6,
                      background: 'var(--mau-code-khoi-nen)',
                      color: 'var(--mau-code-khoi-chu)',
                      fontFamily: 'var(--font-mono)',
                      fontSize: 12,
                      overflowWrap: 'anywhere',
                    }}
                  >
                    {createdPlainToken}
                  </code>
                  <Button
                    variant="secondary"
                    small
                    onClick={() => void flashCopy('plain-token', createdPlainToken)}
                  >
                    {copiedId === 'plain-token' ? t('settings.mcp.copied') : t('settings.mcp.copy')}
                  </Button>
                  <Button
                    variant="secondary"
                    small
                    onClick={() => setCreatedPlainToken(null)}
                  >
                    {t('settings.mcp.tokens.dismissBanner')}
                  </Button>
                </div>
              </div>
            </Alert>
          ) : null}

          {tokens.length === 0 ? (
            <EmptyState>{t('settings.mcp.tokens.empty')}</EmptyState>
          ) : (
            <div
              className="settings-table"
              role="region"
              aria-label={t('settings.mcp.tokens.title')}
              tabIndex={0}
            >
              <table className="bang">
                <thead>
                  <tr>
                    <th>{t('settings.mcp.tokens.table.name')}</th>
                    <th>{t('settings.mcp.tokens.table.prefix')}</th>
                    <th>{t('settings.mcp.tokens.table.scopes')}</th>
                    <th>{t('settings.mcp.tokens.table.lastUsed')}</th>
                    <th>{t('settings.mcp.tokens.table.expires')}</th>
                    <th>{t('settings.mcp.tokens.table.status')}</th>
                    {canManage ? <th /> : null}
                  </tr>
                </thead>
                <tbody>
                  {tokens.map((token) => {
                    const status = tokenStatus(token)
                    return (
                      <tr key={token.id}>
                        <td>
                          <strong>{token.name}</strong>
                        </td>
                        <td style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>
                          {token.keyPrefix}…
                        </td>
                        <td>
                          <div className="hang" style={{ gap: 4, flexWrap: 'wrap' }}>
                            {token.scopes.map((scope) => (
                              <Badge key={scope} tone="muted">
                                {scope}
                              </Badge>
                            ))}
                          </div>
                        </td>
                        <td style={{ fontSize: 12 }}>
                          {token.lastUsedAt
                            ? formatDateTime(token.lastUsedAt)
                            : t('settings.mcp.tokens.neverUsed')}
                        </td>
                        <td style={{ fontSize: 12 }}>
                          {token.expiresAt
                            ? formatDateTime(token.expiresAt)
                            : t('settings.mcp.tokens.neverExpires')}
                        </td>
                        <td>
                          {status === 'active' ? (
                            <Badge tone="success">{t('settings.mcp.tokens.status.active')}</Badge>
                          ) : status === 'revoked' ? (
                            <Badge tone="error">{t('settings.mcp.tokens.status.revoked')}</Badge>
                          ) : (
                            <Badge tone="warning">{t('settings.mcp.tokens.status.expired')}</Badge>
                          )}
                        </td>
                        {canManage ? (
                          <td>
                            <div className="hang" style={{ gap: 6 }}>
                              {status === 'active' ? (
                                <Button
                                  variant="secondary"
                                  small
                                  onClick={() => setTokenToRevoke(token)}
                                >
                                  {t('settings.mcp.tokens.revoke')}
                                </Button>
                              ) : null}
                              <Button
                                variant="danger"
                                small
                                onClick={() => setTokenToDelete(token)}
                              >
                                {t('settings.mcp.tokens.delete')}
                              </Button>
                            </div>
                          </td>
                        ) : null}
                      </tr>
                    )
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </Card>

      {/* 3. Quick Agent Setup Snippets & MCP Skill Package */}
      {setup ? (
        <Card
          title={t('settings.mcp.clients.title')}
          subtitle={t('settings.mcp.clients.subtitle')}
        >
          <div className="cot" style={{ gap: 12 }}>
            <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
              {setup.clientConfigs.map((client) => (
                <Button
                  key={client.id}
                  small
                  variant={activeClient?.id === client.id ? 'primary' : 'secondary'}
                  onClick={() => setSelectedClientId(client.id)}
                >
                  {client.label}
                </Button>
              ))}
            </div>

            <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
              {createdPlainToken
                ? t('settings.mcp.clients.tokenFilledHint')
                : t('settings.mcp.clients.tokenPlaceholderHint')}
            </div>

            {activeClient ? (
              <div className="cot" style={{ gap: 8 }}>
                <div style={{ position: 'relative' }}>
                  <pre
                    style={{
                      margin: 0,
                      padding: 14,
                      borderRadius: 8,
                      background: 'var(--mau-code-khoi-nen)',
                      color: 'var(--mau-code-khoi-chu)',
                      fontFamily: 'var(--font-mono)',
                      fontSize: 12,
                      overflowX: 'auto',
                      lineHeight: 1.5,
                    }}
                  >
                    <code>{renderedClientConfig}</code>
                  </pre>
                </div>

                <div
                  className="hang"
                  style={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}
                >
                  <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                    {t('settings.mcp.clients.skillPathLabel')}{' '}
                    <code
                      style={{
                        fontFamily: 'var(--font-mono)',
                        background: 'var(--mau-code-nen)',
                        padding: '2px 6px',
                        borderRadius: 4,
                        color: 'var(--mau-chu)',
                      }}
                    >
                      {activeClient.skillPath}
                    </code>
                  </span>
                  <Button
                    variant="secondary"
                    small
                    onClick={() => void flashCopy(`client-${activeClient.id}`, renderedClientConfig)}
                  >
                    {copiedId === `client-${activeClient.id}`
                      ? t('settings.mcp.copied')
                      : t('settings.mcp.copy')}
                  </Button>
                </div>
              </div>
            ) : null}

            <div
              className="hang"
              style={{
                gap: 8,
                flexWrap: 'wrap',
                paddingTop: 8,
                borderTop: '1px solid var(--mau-vien)',
              }}
            >
              <a
                className="btn btn--nho"
                href={api.mcpSkillZipUrl(companyId)}
                download="marketing-agent-mcp.zip"
                style={{ textDecoration: 'none' }}
              >
                {t('settings.mcp.clients.downloadZip')}
              </a>
              <a
                className="btn btn--phu btn--nho"
                href={api.mcpSkillMdUrl(companyId)}
                download="SKILL.md"
                style={{ textDecoration: 'none' }}
              >
                {t('settings.mcp.clients.downloadSkillMd')}
              </a>
              <Button
                variant="secondary"
                small
                onClick={() => void flashCopy('skill-md', setup.skillMd)}
              >
                {copiedId === 'skill-md'
                  ? t('settings.mcp.copied')
                  : t('settings.mcp.clients.copySkillMd')}
              </Button>
              <Button
                variant="secondary"
                small
                onClick={() => setShowSkillPreview((prev) => !prev)}
              >
                {showSkillPreview
                  ? t('settings.mcp.clients.hideSkill')
                  : t('settings.mcp.clients.previewSkill')}
              </Button>
            </div>

            {showSkillPreview ? (
              <pre
                style={{
                  margin: 0,
                  maxHeight: 360,
                  overflow: 'auto',
                  padding: 14,
                  borderRadius: 8,
                  background: 'var(--mau-code-khoi-nen)',
                  color: 'var(--mau-code-khoi-chu)',
                  fontFamily: 'var(--font-mono)',
                  fontSize: 12,
                  lineHeight: 1.5,
                  whiteSpace: 'pre-wrap',
                }}
              >
                <code>{setup.skillMd}</code>
              </pre>
            ) : null}
          </div>
        </Card>
      ) : null}

      {/* 4. Outbound MCP Servers */}
      {outboundSection ? (
        <Card
          title={t('settings.mcp.outbound.title')}
          subtitle={t('settings.mcp.outbound.subtitle')}
        >
          {outboundSection}
        </Card>
      ) : null}

      <ConfirmDialog
        open={tokenToRevoke !== null}
        title={t('settings.mcp.tokens.revokeConfirmTitle')}
        description={
          tokenToRevoke
            ? t('settings.mcp.tokens.revokeConfirmDesc', { name: tokenToRevoke.name })
            : ''
        }
        confirmLabel={t('settings.mcp.tokens.revoke')}
        busy={mutatingToken}
        onConfirm={() => void confirmRevoke()}
        onCancel={() => {
          if (!mutatingToken) setTokenToRevoke(null)
        }}
      />

      <ConfirmDialog
        open={tokenToDelete !== null}
        title={t('settings.mcp.tokens.deleteConfirmTitle')}
        description={
          tokenToDelete
            ? t('settings.mcp.tokens.deleteConfirmDesc', { name: tokenToDelete.name })
            : ''
        }
        confirmLabel={t('settings.mcp.tokens.delete')}
        busy={mutatingToken}
        onConfirm={() => void confirmDelete()}
        onCancel={() => {
          if (!mutatingToken) setTokenToDelete(null)
        }}
      />
    </div>
  )
}
