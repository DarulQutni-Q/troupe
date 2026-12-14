import { useEffect, useState } from 'react'
import { SettingsDisclosure } from '@/components/settings/SettingsDisclosure'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

export interface AdvancedGroupProps {
  name: string
  signedIn: boolean
  busy: boolean
  connectUrl: string
  savingConnectUrl: boolean
  onSaveConnectUrl: (url: string) => void
  onTokenSignIn: (token: string) => void
  /** `null` until the host reports its folder. */
  workspaceRoot: string | null
  onSaveWorkspaceRoot: (path: string) => void
}

function FieldRow({
  id,
  inputId,
  label,
  description,
  children
}: {
  id: string
  inputId: string
  label: string
  description: string
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <div id={id} data-settings-row="" className="flex scroll-mt-4 flex-col gap-2 px-4 py-3">
      <div>
        <label htmlFor={inputId} className="text-xs font-medium leading-4 text-foreground">
          {label}
        </label>
        <p className="mt-0.5 text-xs leading-4 text-muted-foreground">{description}</p>
      </div>
      <div className="flex items-center gap-2">{children}</div>
    </div>
  )
}

/** Section 7 of Remote access: rarely used settings, collapsed. */
export function AdvancedGroup(props: AdvancedGroupProps): React.JSX.Element {
  const [url, setUrl] = useState(props.connectUrl)
  const [token, setToken] = useState('')
  const [folder, setFolder] = useState(props.workspaceRoot ?? '')
  useEffect(() => setUrl(props.connectUrl), [props.connectUrl])
  useEffect(() => {
    if (props.workspaceRoot !== null) setFolder(props.workspaceRoot)
  }, [props.workspaceRoot])

  return (
    <SettingsDisclosure
      id={REMOTE_ACCESS_ANCHORS.advanced}
      layout="stacked"
      title={REMOTE_ACCESS_COPY['advanced.title']}
      summary={REMOTE_ACCESS_COPY['advanced.summary']}
    >
      <FieldRow
        id={REMOTE_ACCESS_ANCHORS.serverUrl}
        inputId="remote-access-server-url-input"
        label={REMOTE_ACCESS_COPY['advanced.serverUrl']}
        description={REMOTE_ACCESS_COPY['advanced.serverUrl.description']}
      >
        <Input
          id="remote-access-server-url-input"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          className="h-7 font-mono text-xs"
        />
        <Button
          type="button"
          variant="secondary"
          size="xs"
          disabled={props.savingConnectUrl || url.trim() === props.connectUrl}
          onClick={() => props.onSaveConnectUrl(url)}
        >
          {REMOTE_ACCESS_COPY['advanced.save']}
        </Button>
      </FieldRow>
      {!props.signedIn && (
        <FieldRow
          id={REMOTE_ACCESS_ANCHORS.tokenSignIn}
          inputId="remote-access-token-input"
          label={REMOTE_ACCESS_COPY['advanced.token']}
          description={REMOTE_ACCESS_COPY['advanced.token.description']}
        >
          <Input
            id="remote-access-token-input"
            type="password"
            value={token}
            placeholder="ghp_..."
            onChange={(e) => setToken(e.target.value)}
            className="h-7 font-mono text-xs"
          />
          <Button
            type="button"
            variant="secondary"
            size="xs"
            disabled={!token.trim() || props.busy || props.savingConnectUrl}
            onClick={() => {
              const value = token.trim()
              setToken('')
              props.onTokenSignIn(value)
            }}
          >
            {REMOTE_ACCESS_COPY['advanced.token.action']}
          </Button>
        </FieldRow>
      )}
      {props.workspaceRoot !== null && (
        <FieldRow
          id={REMOTE_ACCESS_ANCHORS.workspaceFolder}
          inputId="remote-access-workspace-input"
          label={REMOTE_ACCESS_COPY['advanced.workspace']}
          description={fillCopy('advanced.workspace.description', { name: props.name })}
        >
          <Input
            id="remote-access-workspace-input"
            value={folder}
            onChange={(e) => setFolder(e.target.value)}
            className="h-7 font-mono text-xs"
          />
          <Button
            type="button"
            variant="secondary"
            size="xs"
            disabled={!folder.trim() || folder.trim() === props.workspaceRoot}
            onClick={() => props.onSaveWorkspaceRoot(folder.trim())}
          >
            {REMOTE_ACCESS_COPY['advanced.save']}
          </Button>
        </FieldRow>
      )}
    </SettingsDisclosure>
  )
}
