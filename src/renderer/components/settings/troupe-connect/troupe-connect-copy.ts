import { remoteAccessStatus, remoteAccessStatusWord } from '@shared/remote-access/status'

export interface FleetStatusLike {
  online: boolean
  e2eeOnly: boolean
  routes: ReadonlyArray<{ kind: string; url?: string }>
}

export const TROUPE_CONNECT_PAGE_ID = 'troupe-connect'

/**
 * Another computer's status word, from the shared vocabulary
 * (`remoteAccessStatus`, #2840 spec 5.2). The route is never part of it.
 */
export function humanFleetStatus(host: FleetStatusLike): string {
  return remoteAccessStatusWord(
    remoteAccessStatus({
      isThisComputer: false,
      adminOff: false,
      linked: true,
      online: host.online,
      directRoute: false,
      needsYou: false
    })
  )
}

export function planSummaryLabel(plan: string, activeHosts: number, maxHosts: number): string {
  const tier = plan === 'pro' ? 'Pro' : plan === 'team' ? 'Team' : 'Free'
  return `${tier} · ${activeHosts} of ${maxHosts} computers`
}
