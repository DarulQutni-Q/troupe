import type {
  ConnectTunnelChoice,
  ConnectTunnelUnavailable,
  TunnelMode
} from '@shared/types/ipc.types'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
/**
 * Web-only "Server" preferences page (gh-1105): reconfigure the
 * `termul-server` the browser is connected to — address, port, updates —
 * using the same {@link ServerSetupWizard} as first-run setup, in
 * `mode="reconfigure"` pre-filled from `GET /server/config`.
 *
 * Applying persists `server-config.json` and restarts the server, so the
 * page warns up front and the wizard hands off to the restarting screen
 * (the browser is polled+redirected to the new origin, with `#token=` when
 * the server issued a web auth token).
 *
 * The page is hidden on the desktop app (no `termul-server` to configure —
 * the mirror of `UpdatesSection`'s desktop-only gate, issue #843). On a
 * desktop shared-live host the `/server/config` routes aren't registered
 * (404) — the fetch failure surfaces as the error state with Try again.
 *
 * Who can connect, the tunnel address and pairing live in Settings > Remote
 * access (#2840); this page links there instead.
 */

import type { ServerSetupAnswers } from '@shared/types/server-setup.types'
import { useEffect, useRef, useState } from 'react'
import {
  REMOTE_ACCESS_COPY,
  REMOTE_ACCESS_PAGE_ID
} from '@/components/settings/remote-access/remote-access-copy'
import { rowId } from '@/components/settings/row-id'
import {
  SETTINGS_CARD_CLASS,
  SettingsCard,
  SettingsGroup
} from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow } from '@/components/settings/SettingsRow'
import { ServerSetupWizard } from '@/components/setup/ServerSetupWizard'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { hostLocalCredential } from '@/lib/host-local-credential'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext, retryServerRemotePolicy } from '@/lib/tauri-runtime'
import { cn } from '@/lib/utils'
import { webSetupApi } from '@/lib/web-setup-api'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

/** The web-only Server section of About. Renders nothing on the desktop. */
export function ServerSection(): React.JSX.Element | null {
  // Web-only (AGENTS.md): the whole page is hidden on the desktop runtime.
  if (isTauriContext()) return null
  return <ServerSectionInner />
}

function ServerSectionInner(): React.JSX.Element {
  const [config, setConfig] = useState<ServerSetupAnswers | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [attempt, setAttempt] = useState(0)
  // Remote access changes "Let my devices make changes" live, but only with
  // the host-local credential. A browser without it (a localhost owner that
  // opened the page directly) keeps the restart-based switch here.
  const [canChangeWritesLive] = useState(() => hostLocalCredential() !== undefined)

  // biome-ignore lint/correctness/useExhaustiveDependencies: attempt intentionally re-runs the load (Try again button)
  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    void webSetupApi
      .getServerConfig()
      .then((res) => {
        if (cancelled) return
        if (res.success) {
          setConfig(res.data.config)
          setLoading(false)
        } else {
          void logFrontendError({
            level: 'warn',
            source: 'ServerSection',
            message: `GET /server/config failed (code ${res.code})`
          })
          setError('Could not load the server settings.')
          setLoading(false)
        }
      })
      .catch((err) => {
        if (cancelled) return
        void logFrontendError({
          level: 'warn',
          source: 'ServerSection',
          message: `GET /server/config threw: ${err instanceof Error ? err.message : String(err)}`
        })
        setError('Could not load the server settings.')
        setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [attempt])

  return (
    <>
      <SettingsGroup title="Server">
        <SettingsNotice tone="warning">
          Saving these settings restarts the server. You're taken to the new address automatically —
          anyone else connected has to reload.
        </SettingsNotice>
        <div id={rowId('server-config')} className="scroll-mt-4">
          {loading ? (
            <div className={cn('flex items-center justify-center py-6', SETTINGS_CARD_CLASS)}>
              <Spinner label="Loading server settings" />
            </div>
          ) : error ? (
            <div className={cn('flex items-center gap-3 px-4 py-3', SETTINGS_CARD_CLASS)}>
              <p role="alert" className="min-w-0 flex-1 text-xs text-destructive">
                {error}
              </p>
              <Button
                type="button"
                size="xs"
                variant="secondary"
                onClick={() => {
                  retryServerRemotePolicy()
                  setAttempt((n) => n + 1)
                }}
              >
                Try again
              </Button>
            </div>
          ) : config ? (
            <ServerSetupWizard
              mode="reconfigure"
              initial={config}
              hideRemoteWrites={canChangeWritesLive}
            />
          ) : null}
        </div>
        <SettingsCard>
          <SettingsRow
            id={rowId('who-can-connect')}
            label={REMOTE_ACCESS_COPY['about.whoCanConnect']}
            description={REMOTE_ACCESS_COPY['about.whoCanConnect.description']}
            layout="inline"
          >
            <Button
              type="button"
              size="xs"
              variant="secondary"
              onClick={() => useSettingsModalStore.getState().setAppPage(REMOTE_ACCESS_PAGE_ID)}
            >
              {REMOTE_ACCESS_COPY['page.title']}
            </Button>
          </SettingsRow>
        </SettingsCard>
      </SettingsGroup>
    </>
  )
}

const QUICK_TUNNEL: TunnelMode = { mode: 'quick' }

/** Why the Connect choice is hidden; an unlinked host says nothing, since Connect is opt-in. */
export const CONNECT_TUNNEL_UNAVAILABLE: Partial<Record<ConnectTunnelUnavailable, string>> = {
  'e2ee-only': 'The Troupe Connect address is off while end-to-end encrypted relay only is on.',
  'not-provisioned': 'Troupe Connect has not assigned this host an address yet.'
}

export function TunnelAddressSettings({
  saved = QUICK_TUNNEL,
  loading = false,
  error: loadError = null,
  disabled = false,
  adminText = 'Turned off by your administrator',
  running = false,
  connectTunnel = null,
  onSave,
  onRetry
}: {
  saved?: TunnelMode
  connectTunnel?: ConnectTunnelChoice | null
  loading?: boolean
  error?: string | null
  running?: boolean
  adminText?: string | null
  disabled?: boolean
  onSave: (mode: TunnelMode) => Promise<void>
  onRetry?: () => void
}): React.JSX.Element {
  const [mode, setMode] = useState<TunnelMode['mode']>(saved.mode)
  const [tunnelId, setTunnelId] = useState(saved.mode === 'named' ? saved.tunnelId : '')
  const [credentialsFile, setCredentialsFile] = useState(
    saved.mode === 'named' ? saved.credentialsFile : ''
  )
  const [hostname, setHostname] = useState(saved.mode === 'named' ? saved.hostname : '')
  const [url, setUrl] = useState(saved.mode === 'external' ? saved.url : '')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [success, setSuccess] = useState(false)
  const preserveDraft = useRef(false)
  useEffect(() => {
    if (preserveDraft.current) return
    setMode(saved.mode)
    if (saved.mode === 'named') {
      setTunnelId(saved.tunnelId)
      setCredentialsFile(saved.credentialsFile)
      setHostname(saved.hostname)
    }
    if (saved.mode === 'external') setUrl(saved.url)
  }, [saved])
  const submit = async () => {
    setError(null)
    setSuccess(false)
    const value: TunnelMode =
      mode === 'named'
        ? { mode, tunnelId, credentialsFile, hostname }
        : mode === 'external'
          ? { mode, url }
          : mode === 'managed'
            ? { mode }
            : { mode: 'quick' }
    if (mode === 'external') {
      try {
        const parsed = new URL(url)
        if (
          parsed.protocol !== 'https:' ||
          !parsed.hostname ||
          parsed.username ||
          parsed.password ||
          url.includes('?') ||
          url.includes('#')
        ) {
          setError('public URL requires HTTPS without userinfo, query or fragment')
          return
        }
      } catch {
        setError('invalid public URL')
        return
      }
    }
    if (
      mode === 'named' &&
      (!tunnelId.trim() ||
        !credentialsFile.trim() ||
        !hostname ||
        !/^[a-zA-Z0-9.-]+$/.test(hostname))
    ) {
      setError('invalid named tunnel configuration')
      return
    }
    setBusy(true)
    preserveDraft.current = true
    try {
      await onSave(value)
      preserveDraft.current = false
      setSuccess(true)
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : typeof err === 'object' && err && 'message' in err
            ? String(err.message)
            : String(err)
      )
    } finally {
      setBusy(false)
    }
  }
  return (
    <div className="space-y-3">
      {disabled && adminText && <p className="text-sm text-muted-foreground">{adminText}</p>}
      {running && (
        <p className="text-xs text-muted-foreground">
          Turn remote access off to change the address.
        </p>
      )}
      {loading && <Spinner label="Loading tunnel address" />}
      {loadError && (
        <>
          <p role="alert" className="text-sm text-destructive">
            {loadError}
          </p>
          <Button variant="secondary" size="xs" onClick={onRetry}>
            Try again
          </Button>
        </>
      )}
      <fieldset
        disabled={disabled || running || loading || busy || !!loadError}
        className="space-y-3"
      >
        <Label htmlFor="tunnel-mode">Tunnel address</Label>
        <Select
          value={mode}
          onValueChange={(value) => {
            setMode(value as TunnelMode['mode'])
            setError(null)
            setSuccess(false)
          }}
        >
          <SelectTrigger id="tunnel-mode">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="quick">Quick tunnel</SelectItem>
            <SelectItem value="named">Named Cloudflare tunnel</SelectItem>
            <SelectItem value="external">Use my own URL</SelectItem>
            {(connectTunnel?.available || mode === 'managed') && (
              <SelectItem value="managed">Troupe Connect address (stable)</SelectItem>
            )}
          </SelectContent>
        </Select>
        {connectTunnel?.unavailableReason &&
          CONNECT_TUNNEL_UNAVAILABLE[connectTunnel.unavailableReason] && (
            <p className="text-xs text-muted-foreground">
              {CONNECT_TUNNEL_UNAVAILABLE[connectTunnel.unavailableReason]}
            </p>
          )}
        {mode === 'managed' && connectTunnel?.hostname && (
          <p className="text-sm break-all">https://{connectTunnel.hostname}</p>
        )}
        {mode === 'named' && (
          <>
            <Label htmlFor="tunnel-id">Tunnel ID</Label>
            <Input id="tunnel-id" value={tunnelId} onChange={(e) => setTunnelId(e.target.value)} />
            <Label htmlFor="tunnel-credentials">Credentials file path</Label>
            <Input
              id="tunnel-credentials"
              value={credentialsFile}
              onChange={(e) => setCredentialsFile(e.target.value)}
            />
            <Label htmlFor="tunnel-hostname">Hostname</Label>
            <Input
              id="tunnel-hostname"
              value={hostname}
              onChange={(e) => setHostname(e.target.value)}
            />
            <p className="text-xs text-muted-foreground">
              Provision DNS and Cloudflare credentials on the host. Enter only the file path.
            </p>
            {hostname && <p className="text-sm break-all">https://{hostname}</p>}
          </>
        )}
        {mode === 'external' && (
          <>
            <Label htmlFor="tunnel-url">HTTPS URL</Label>
            <Input id="tunnel-url" value={url} onChange={(e) => setUrl(e.target.value)} />
            <p className="text-xs text-muted-foreground">
              Route this address to the host before saving.
            </p>
          </>
        )}
        <p className="text-xs text-muted-foreground">
          {mode === 'quick'
            ? 'This address changes every time the tunnel restarts'
            : 'This address stays the same across restarts'}
        </p>
        <Button variant="secondary" size="xs" onClick={() => void submit()}>
          {busy ? 'Saving…' : 'Save and start tunnel'}
        </Button>
      </fieldset>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      {success && (
        <p role="status" className="text-xs text-muted-foreground">
          Tunnel address saved
        </p>
      )}
    </div>
  )
}
