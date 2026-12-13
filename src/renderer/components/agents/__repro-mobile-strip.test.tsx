import { cleanup, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import type { ServerCapabilityState } from '@/lib/tauri-runtime'

const { mockShell, mockCapability } = vi.hoisted(() => ({
  mockShell: { current: true },
  mockCapability: {
    current: { admitted: true, inFlight: false, resolved: true } as ServerCapabilityState
  }
}))

vi.mock('@/hooks/use-mobile-web-shell', async () => {
  const actual = await vi.importActual<typeof import('@/hooks/use-mobile-web-shell')>(
    '@/hooks/use-mobile-web-shell'
  )
  return { ...actual, useMobileWebShell: () => mockShell.current }
})

vi.mock('@/lib/tauri-runtime', () => ({
  isTauriContext: () => false,
  serverAdmitsRemoteWrites: () => mockCapability.current.admitted,
  subscribeServerCapability: () => () => {},
  getServerCapabilitySnapshot: () => () => mockCapability.current
}))

vi.mock('@/components/chat/AgentChatPanel', () => ({ AgentChatPanel: () => null }))
vi.mock('@/lib/worktree-context', () => ({
  getDefaultCwdForProject: () => '/work',
  getProjectRootPath: () => '/work'
}))
vi.mock('@/stores/project-store', () => {
  const p = { id: 'p1', name: 'P', path: '/work', isGitRepo: true, gitBranch: 'feat/x' }
  const state = { activeProjectId: 'p1', projects: [p] }
  const useProjectStore = (sel?: (s: typeof state) => unknown) => (sel ? sel(state) : state)
  ;(useProjectStore as unknown as { getState: () => typeof state }).getState = () => state
  return { useProjectStore, useActiveProject: () => p }
})
vi.mock('@/stores/terminal-store', () => {
  const state = {
    terminals: [] as unknown[],
    isTerminalLimitReached: () => false,
    setTerminals: vi.fn(),
    selectTerminal: vi.fn()
  }
  const useTerminalStore = (sel?: (s: typeof state) => unknown) => (sel ? sel(state) : state)
  ;(useTerminalStore as unknown as { getState: () => typeof state }).getState = () => state
  return { useTerminalStore, GLOBAL_TERMINAL_LIMIT: 30 }
})
vi.mock('@/lib/worktree-api', () => ({
  worktreeApi: {
    create: vi.fn(),
    copyIncludeFiles: vi.fn(),
    resolveBaseBranch: vi.fn(async () => ({
      success: true,
      data: { defaultBase: 'feat/x', currentBranch: 'feat/x', isDetached: false }
    })),
    list: vi.fn(),
    remove: vi.fn(),
    branches: vi.fn(async () => ({ success: true, data: ['feat/x'] })),
    checkDirty: vi.fn(),
    removeAllManaged: vi.fn(),
    parseGitignore: vi.fn(),
    createSymlinks: vi.fn(),
    ensureSymlinks: vi.fn(),
    archive: vi.fn(),
    restore: vi.fn(),
    mergePreview: vi.fn(),
    mergeExecute: vi.fn()
  }
}))

// Shim Radix Select to a native <select> so jsdom exposes the options.
vi.mock('@/components/ui/select', async () => {
  const { createContext, useContext, Children, isValidElement } = await import('react')
  type Item = { value: string; label: React.ReactNode }
  const SelectCtx = createContext<{
    value?: string
    onValueChange?: (v: string) => void
    items: Item[]
  }>({ items: [] })
  const SelectItem = (_props: { value: string; children: React.ReactNode }) => null
  return {
    Select: ({
      value,
      onValueChange,
      children
    }: {
      value?: string
      onValueChange?: (v: string) => void
      children: React.ReactNode
    }) => {
      const items: Item[] = []
      const walk = (node: React.ReactNode): void => {
        if (!isValidElement(node)) return
        if (node.type === SelectItem)
          items.push({ value: node.props.value, label: node.props.children })
        Children.forEach(node.props.children, walk)
      }
      Children.forEach(children, walk)
      return (
        <SelectCtx.Provider value={{ value, onValueChange, items }}>{children}</SelectCtx.Provider>
      )
    },
    SelectTrigger: ({
      className,
      children,
      ...props
    }: {
      className?: string
      children?: React.ReactNode
      [k: string]: unknown
    }) => {
      const ctx = useContext(SelectCtx)
      const ariaLabel = (props as Record<string, unknown>)['aria-label'] as string | undefined
      return (
        <select
          className={className}
          value={ctx.value ?? ''}
          onChange={(e) => ctx.onValueChange?.(e.target.value)}
          aria-label={ariaLabel}
        >
          {ctx.items.map((item) => (
            <option key={item.value} value={item.value}>
              {item.label}
            </option>
          ))}
        </select>
      )
    },
    SelectValue: () => null,
    SelectContent: ({ children }: { children: React.ReactNode }) => <>{children}</>,
    SelectItem,
    SelectGroup: ({ children }: { children: React.ReactNode }) => <>{children}</>,
    SelectLabel: () => null,
    SelectSeparator: () => null,
    SelectScrollUpButton: () => null,
    SelectScrollDownButton: () => null
  }
})

import { AgentLauncher } from '@/components/agents/AgentLauncher'

afterEach(() => cleanup())

describe('mobile launcher context strip repro', () => {
  it('renders the strip + isolation picker on mobile shell', async () => {
    render(
      <TooltipProvider>
        <MemoryRouter>
          <AgentLauncher paneId="pane-repro" />
        </MemoryRouter>
      </TooltipProvider>
    )
    await screen.findByLabelText('Agent prompt')
    const strip = document.querySelector('[data-agent-launcher-context-strip="true"]')
    const picker = screen.queryByLabelText('Isolation mode')
    expect(strip).toBeInTheDocument()
    expect(picker).toBeInTheDocument()
  })
})
