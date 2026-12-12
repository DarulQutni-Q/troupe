import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  _resetDeviceChangesRequestForTesting,
  acknowledgeChangesApproved,
  askToMakeChanges,
  changesRefusalFromCode,
  formatApprovalCode,
  getDeviceChangesRequest,
  noteDeviceAuthenticated
} from './device-changes-request'

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

afterEach(() => {
  _resetDeviceChangesRequestForTesting()
})

const PHONE = { id: 'dev-1', access: 'view-only' } as const
const HOME = { id: 'host-1', displayName: 'HOME' }

function refusal(code: string): Error & { code: string } {
  return Object.assign(new Error(code), { code })
}

describe('device changes request (this device)', () => {
  it('formats a six-digit code as two groups of three', () => {
    expect(formatApprovalCode('482913')).toBe('482 913')
    expect(formatApprovalCode('12')).toBe('12')
  })

  it('stays idle for a device that cannot ask to make changes', async () => {
    // A paired view-only device: no `canRequestChanges`.
    await noteDeviceAuthenticated({ device: { access: 'view-only' } })
    expect(getDeviceChangesRequest().status).toBe('none')
    await noteDeviceAuthenticated({ device: { access: 'full-control' } })
    expect(getDeviceChangesRequest().status).toBe('none')
  })

  it('shows the code from the enrollment reply without asking again', async () => {
    const requestChanges = vi.fn()
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, changesRequested: true, approvalCode: '482913' },
      requestChanges
    )
    expect(getDeviceChangesRequest()).toEqual({
      status: 'requested',
      code: '482913',
      hostName: 'HOME',
      refusal: null
    })
    expect(requestChanges).not.toHaveBeenCalled()
  })

  it('asks for the code after a sign-in that carried none when it holds none', async () => {
    const requestChanges = vi.fn(async () => ({ deviceId: 'dev-1', approvalCode: '105377' }))
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, changesRequested: true },
      requestChanges
    )
    expect(requestChanges).toHaveBeenCalledTimes(1)
    expect(getDeviceChangesRequest()).toEqual({
      status: 'requested',
      code: '105377',
      hostName: 'HOME',
      refusal: null
    })
  })

  it('keeps the code it holds across reconnects to the same host and device', async () => {
    const requestChanges = vi.fn(async () => ({ deviceId: 'dev-1', approvalCode: '999999' }))
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, changesRequested: true, approvalCode: '482913' },
      requestChanges
    )
    // Every reconnect replies `changesRequested: true` without a code.
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, changesRequested: true },
      requestChanges
    )
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, changesRequested: true },
      requestChanges
    )
    expect(requestChanges).not.toHaveBeenCalled()
    expect(getDeviceChangesRequest().code).toBe('482913')

    // Another host (or device) does not reuse it.
    await noteDeviceAuthenticated(
      { device: PHONE, host: { id: 'host-2', displayName: 'WORK' }, changesRequested: true },
      requestChanges
    )
    expect(requestChanges).toHaveBeenCalledTimes(1)
    expect(getDeviceChangesRequest().code).toBe('999999')
  })

  it('offers Make changes to a view-only Connect device without a request and asks on demand', async () => {
    let resolve: (value: { deviceId: string; approvalCode: string }) => void = () => {}
    const requestChanges = vi.fn(
      () => new Promise<{ deviceId: string; approvalCode: string }>((r) => (resolve = r))
    )
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, canRequestChanges: true },
      requestChanges
    )
    expect(getDeviceChangesRequest()).toEqual({
      status: 'available',
      code: null,
      hostName: 'HOME',
      refusal: null
    })
    expect(requestChanges).not.toHaveBeenCalled()

    const asking = askToMakeChanges()
    expect(getDeviceChangesRequest().status).toBe('asking')
    resolve({ deviceId: 'dev-1', approvalCode: '482913' })
    await asking
    expect(getDeviceChangesRequest()).toEqual({
      status: 'requested',
      code: '482913',
      hostName: 'HOME',
      refusal: null
    })
  })

  it('maps every refusal and offers Make changes again only when it may work later', async () => {
    expect(changesRefusalFromCode('DEVICE_CHANGES_DENIED')).toBe('denied')
    expect(changesRefusalFromCode('DEVICE_CHANGES_TOO_SOON')).toBe('too-soon')
    expect(changesRefusalFromCode('DEVICE_CHANGES_HOST_VIEW_ONLY')).toBe('host-view-only')
    expect(changesRefusalFromCode('REMOTE_POLICY_VIEW_ONLY')).toBe('admin-view-only')
    expect(changesRefusalFromCode('PAIRING_PENDING_LIMIT')).toBe('busy')
    expect(changesRefusalFromCode(null)).toBe('failed')

    const requestChanges = vi.fn(async () => {
      throw refusal('DEVICE_CHANGES_HOST_VIEW_ONLY')
    })
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, canRequestChanges: true },
      requestChanges
    )
    await askToMakeChanges()
    expect(getDeviceChangesRequest()).toEqual({
      status: 'refused',
      code: null,
      hostName: 'HOME',
      refusal: 'host-view-only'
    })
    // No Make changes while the computer lets devices view only.
    await askToMakeChanges()
    expect(requestChanges).toHaveBeenCalledTimes(1)
  })

  it('keeps a denial across reconnects so the device does not ask again at once', async () => {
    const requestChanges = vi.fn(async () => {
      throw refusal('DEVICE_CHANGES_DENIED')
    })
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, canRequestChanges: true },
      requestChanges
    )
    await askToMakeChanges()
    expect(getDeviceChangesRequest().refusal).toBe('denied')
    await noteDeviceAuthenticated(
      { device: PHONE, host: HOME, canRequestChanges: true },
      requestChanges
    )
    expect(getDeviceChangesRequest().refusal).toBe('denied')
    expect(requestChanges).toHaveBeenCalledTimes(1)
  })

  it('reports approval once when a requesting device comes back with full control', async () => {
    await noteDeviceAuthenticated({
      device: PHONE,
      host: HOME,
      changesRequested: true,
      approvalCode: '482913'
    })
    await noteDeviceAuthenticated({ device: { ...PHONE, access: 'full-control' }, host: HOME })
    expect(getDeviceChangesRequest()).toEqual({
      status: 'approved',
      code: null,
      hostName: 'HOME',
      refusal: null
    })
    acknowledgeChangesApproved()
    expect(getDeviceChangesRequest().status).toBe('none')
  })

  it('offers Make changes again when the request closed without approval', async () => {
    await noteDeviceAuthenticated({
      device: PHONE,
      host: HOME,
      changesRequested: true,
      approvalCode: '482913'
    })
    await noteDeviceAuthenticated({ device: PHONE, host: HOME, canRequestChanges: true })
    expect(getDeviceChangesRequest().status).toBe('available')
  })
})
