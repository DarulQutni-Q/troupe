import { create } from 'zustand'
import { logFrontendError } from '@/lib/log-api'

/** The three steps of "Set up remote access" (spec section 3.2). */
export type SetupStep = 'sign-in' | 'access' | 'open'

/** Where the flow was started from, for the boundary log. */
export type SetupSource = 'status-card' | 'popover' | 'first-run' | 'resume'

/**
 * The URL fragment parameter first run adds to the landing URL after the
 * server restarts (`#setup=remote-access`), so the flow opens on the new origin.
 */
export const SETUP_FRAGMENT_KEY = 'setup'
export const SETUP_FRAGMENT_VALUE = 'remote-access'

/**
 * Set while a web GitHub sign-in started from the flow leaves the page, so
 * the flow opens again when the browser comes back signed in.
 */
export const SETUP_RESUME_KEY = 'troupe.remoteAccessSetup.resume'

interface SetupStore {
  open: boolean
  /** The step to start at; `null` lets the dialog pick from the link state. */
  startStep: SetupStep | null
  source: SetupSource | null
}

export const useRemoteAccessSetupStore = create<SetupStore>(() => ({
  open: false,
  startStep: null,
  source: null
}))

/** Open the guided flow. `startStep: 'open'` jumps to the QR (Open on another device). */
export function openRemoteAccessSetup(
  source: SetupSource,
  options: { startStep?: SetupStep } = {}
): void {
  void logFrontendError({
    level: 'info',
    source: 'RemoteAccessSetup',
    message: `setup flow opened from ${source}${options.startStep ? ` at ${options.startStep}` : ''}`
  })
  useRemoteAccessSetupStore.setState({
    open: true,
    startStep: options.startStep ?? null,
    source
  })
}

export function closeRemoteAccessSetup(): void {
  forgetSetupResume()
  useRemoteAccessSetupStore.setState({ open: false, startStep: null, source: null })
}

export function rememberSetupResume(): void {
  try {
    window.sessionStorage.setItem(SETUP_RESUME_KEY, '1')
  } catch {
    // Storage blocked: the user opens the flow again by hand.
  }
}

function forgetSetupResume(): void {
  try {
    window.sessionStorage.removeItem(SETUP_RESUME_KEY)
  } catch {
    // Nothing to forget.
  }
}

/**
 * Whether this page load should open the flow: first run's
 * `#setup=remote-access` landing (stripped from the address bar), or a web
 * sign-in that left from the flow. Reading clears both.
 */
export function takeSetupIntent(): boolean {
  let wanted = false
  try {
    const fragment = new URLSearchParams(window.location.hash.slice(1))
    if (fragment.get(SETUP_FRAGMENT_KEY) === SETUP_FRAGMENT_VALUE) {
      wanted = true
      fragment.delete(SETUP_FRAGMENT_KEY)
      const rest = fragment.toString()
      window.history.replaceState(
        null,
        '',
        window.location.pathname + window.location.search + (rest ? `#${rest}` : '')
      )
    }
  } catch {
    // A malformed fragment opens nothing.
  }
  try {
    if (window.sessionStorage.getItem(SETUP_RESUME_KEY) === '1') {
      wanted = true
      window.sessionStorage.removeItem(SETUP_RESUME_KEY)
    }
  } catch {
    // Storage blocked.
  }
  return wanted
}
