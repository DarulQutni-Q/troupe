import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { DeviceChangesBanner } from '@/components/DeviceChangesBanner'
import {
  _resetDeviceChangesRequestForTesting,
  getDeviceChangesRequest,
  noteDeviceAuthenticated
} from '@/lib/device-changes-request'

const { toastSuccess } = vi.hoisted(() => ({ toastSuccess: vi.fn() }))
vi.mock('sonner', () => ({ toast: { success: toastSuccess } }))
vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

afterEach(() => {
  _resetDeviceChangesRequestForTesting()
  toastSuccess.mockReset()
})

describe('DeviceChangesBanner', () => {
  it('renders nothing for a device that is not asking to make changes', () => {
    render(<DeviceChangesBanner />)
    expect(screen.queryByTestId('device-changes-banner')).toBeNull()
  })

  it('shows view only for now with the code to show on the computer', async () => {
    render(<DeviceChangesBanner />)
    await act(async () => {
      await noteDeviceAuthenticated({
        device: { id: 'dev-1', access: 'view-only', origin: 'connect' },
        host: { id: 'host-1', displayName: 'HOME' },
        changesRequested: true,
        approvalCode: '482913'
      })
    })
    const banner = screen.getByTestId('device-changes-banner')
    expect(banner).toHaveTextContent('View only for now · show this code to make changes')
    expect(banner).toHaveTextContent('482 913')
  })

  it('toasts once when the owner approved, then hides', async () => {
    render(<DeviceChangesBanner />)
    await act(async () => {
      await noteDeviceAuthenticated({
        device: { id: 'dev-1', access: 'view-only', origin: 'connect' },
        host: { id: 'host-1', displayName: 'HOME' },
        changesRequested: true,
        approvalCode: '482913'
      })
    })
    await act(async () => {
      await noteDeviceAuthenticated({
        device: { id: 'dev-1', access: 'full-control', origin: 'connect' },
        host: { id: 'host-1', displayName: 'HOME' }
      })
    })
    expect(toastSuccess).toHaveBeenCalledTimes(1)
    expect(toastSuccess).toHaveBeenCalledWith('You can make changes on HOME now.')
    expect(screen.queryByTestId('device-changes-banner')).toBeNull()
    expect(getDeviceChangesRequest().status).toBe('none')
  })

  it('offers Make changes, then shows the code the computer checks', async () => {
    const requestChanges = vi.fn(async () => ({ deviceId: 'dev-1', approvalCode: '482913' }))
    render(<DeviceChangesBanner />)
    await act(async () => {
      await noteDeviceAuthenticated(
        {
          device: { id: 'dev-1', access: 'view-only', origin: 'connect' },
          host: { id: 'host-1', displayName: 'HOME' }
        },
        requestChanges
      )
    })
    const banner = screen.getByTestId('device-changes-banner')
    expect(banner).toHaveTextContent('View only on HOME')
    expect(requestChanges).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Make changes' }))
    await waitFor(() => expect(banner).toHaveTextContent('482 913'))
    expect(banner).toHaveTextContent('View only for now · show this code to make changes')
    expect(screen.queryByRole('button', { name: 'Make changes' })).toBeNull()
  })

  it('explains a computer that lets devices view only, without Make changes', async () => {
    const requestChanges = vi.fn(async () => {
      throw Object.assign(new Error('view only'), { code: 'DEVICE_CHANGES_HOST_VIEW_ONLY' })
    })
    render(<DeviceChangesBanner />)
    await act(async () => {
      await noteDeviceAuthenticated(
        {
          device: { id: 'dev-1', access: 'view-only', origin: 'connect' },
          host: { id: 'host-1', displayName: 'HOME' }
        },
        requestChanges
      )
    })
    fireEvent.click(screen.getByRole('button', { name: 'Make changes' }))
    await waitFor(() =>
      expect(screen.getByTestId('device-changes-banner')).toHaveTextContent(
        'HOME lets devices view only. Change it on HOME in Settings > Remote access.'
      )
    )
    expect(screen.queryByRole('button', { name: 'Make changes' })).toBeNull()
  })

  it('shows a denial with Make changes to try again later', async () => {
    const requestChanges = vi.fn(async () => {
      throw Object.assign(new Error('denied'), { code: 'DEVICE_CHANGES_DENIED' })
    })
    render(<DeviceChangesBanner />)
    await act(async () => {
      await noteDeviceAuthenticated(
        {
          device: { id: 'dev-1', access: 'view-only', origin: 'connect' },
          host: { id: 'host-1', displayName: 'HOME' }
        },
        requestChanges
      )
    })
    fireEvent.click(screen.getByRole('button', { name: 'Make changes' }))
    await waitFor(() =>
      expect(screen.getByTestId('device-changes-banner')).toHaveTextContent(
        'HOME said no for now. Try again in a few minutes.'
      )
    )
    expect(screen.getByRole('button', { name: 'Make changes' })).toBeEnabled()
  })
})
