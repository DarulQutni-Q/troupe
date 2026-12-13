import { type APIRequestContext, expect, request, test } from 'playwright/test'
import { E2E_BASE_URL, E2E_TOKEN } from './helpers'
import { chatTab, openWorkspace, selectProject, startNewChat } from './ui'

/**
 * TEMP lane driver for PR AS0 owner verification (uncommitted on purpose —
 * the committed coverage is fake-agent-markers.spec.ts). One case per live
 * lane of the plan, each leaving a screenshot in /tmp/swarm-AS0/owner/.
 */

test.setTimeout(300_000)

const OUT = '/tmp/swarm-AS0/owner'

test.beforeEach(async ({ page }) => {
  // Phone lanes drive their own launch flow (the Rail selector only exists
  // in the desktop shell).
  if ((page.viewportSize()?.width ?? 1440) < 600) return
  await openWorkspace(page)
  await selectProject(page, 'proj-c')
})

/**
 * launchChat waits for the tab named by the FULL prompt — tab labels
 * truncate at ~35 chars, so marker-long prompts never match. Wait on the
 * title prefix instead (the tab name starts with the prompt).
 */
async function launchChatTitled(
  page: Parameters<typeof openWorkspace>[0],
  title: string,
  marker: string
) {
  const composer = await startNewChat(page)
  await expect(async () => {
    await composer.focus()
    await page.keyboard.press('ControlOrMeta+A')
    await page.keyboard.insertText(`${title} ${marker}`)
    await expect(composer).toHaveText(`${title} ${marker}`, { timeout: 2_500 })
  }).toPass({ timeout: 40_000 })
  await page.keyboard.press('Enter')
  await chatTab(page, title).waitFor({ state: 'visible' })
}

function paneFor(page: Parameters<typeof chatTab>[0], title: string) {
  return page.locator('[data-pane-content]').filter({ has: chatTab(page, title) })
}

function backgroundSegment(page: Parameters<typeof chatTab>[0], title: string) {
  return paneFor(page, title).getByRole('button', { name: /^Background commands: / })
}

test('lane1 regression scenario (subagents wire form)', async ({ page }) => {
  const title = 'as0 regression'
  await launchChatTitled(page, title, '[SUBAGENTS:4] [BG_TAIL:8]')
  const pill = paneFor(page, title).getByRole('button', { name: /^Subagents:/ })
  await expect(pill).toHaveAccessibleName(/2 working/, { timeout: 30_000 })
  await page.screenshot({ path: `${OUT}/as0-regression.png` })
  await expect(pill).toHaveAccessibleName(/2 done/, { timeout: 60_000 })
})

test('lane2 [BG_SHELL:8] rail segment runs then ends', async ({ page }) => {
  const title = 'as0 bg shell'
  await launchChatTitled(page, title, '[BG_SHELL:8]')
  const seg = backgroundSegment(page, title)
  await expect(seg).toHaveAccessibleName(/^Background commands: 1 running$/)
  await page.screenshot({ path: `${OUT}/as0-bg-shell.png` })
  await expect(seg).toHaveAccessibleName(/^Background commands: 1 ended$/, {
    timeout: 25_000
  })
})

test('lane3 [BG_OPEN:8] open call runs after its turn', async ({ page }) => {
  const title = 'as0 bg open'
  await launchChatTitled(page, title, '[BG_OPEN:8]')
  const seg = backgroundSegment(page, title)
  await expect(seg).toHaveAccessibleName(/^Background commands: 1 running$/)
  await page.screenshot({ path: `${OUT}/as0-bg-open.png` })
  await expect(seg).toHaveAccessibleName(/^Background commands: 1 ended$/, {
    timeout: 25_000
  })
})

test('lane4 [UNPROMPTED:4] composer Stop then Send', async ({ page }) => {
  const title = 'as0 unprompted'
  await launchChatTitled(page, title, '[UNPROMPTED:4]')
  const pane = paneFor(page, title)
  const stop = pane.getByRole('button', { name: 'Cancel turn' })
  await expect(stop).toBeVisible({ timeout: 20_000 })
  await page.screenshot({ path: `${OUT}/as0-unprompted.png` })
  await expect(pane.getByRole('button', { name: 'Send message' })).toBeVisible({
    timeout: 60_000
  })
})

test('lane5 [SPAWN DURATION:6] sub-agent row works then done', async ({ page }) => {
  const title = 'as0 spawn'
  await launchChatTitled(page, title, '[SPAWN:fake-longrun:[DURATION:6]]')
  const pill = paneFor(page, title).getByRole('button', { name: /^Subagents:/ })
  await expect(pill).toHaveAccessibleName(/1 working/, { timeout: 60_000 })
  await page.screenshot({ path: `${OUT}/as0-spawn.png` })
  await expect(pill).toHaveAccessibleName(/1 done/, { timeout: 90_000 })
})

test('lane6 [SPAWN PERMISSION] child approval card in parent composer', async ({ page }) => {
  const title = 'as0 spawn permission'
  await launchChatTitled(page, title, '[SPAWN:fake-longrun:[PERMISSION]]')
  const card = page.getByRole('region', { name: 'Approval needed' })
  await expect(card).toBeVisible({ timeout: 60_000 })
  await expect(card).toContainText('Run the e2e tool')
  await page.screenshot({ path: `${OUT}/as0-spawn-permission.png` })
})

test('lane9 [SPAWN DURATION:30] row survives a reload', async ({ page }) => {
  const title = 'as0 spawn reload'
  await launchChatTitled(page, title, '[SPAWN:fake-longrun:[DURATION:30]]')
  const pill = paneFor(page, title).getByRole('button', { name: /^Subagents:/ })
  await expect(pill).toHaveAccessibleName(/1 working/, { timeout: 60_000 })

  await page.reload()
  await openWorkspace(page)
  await selectProject(page, 'proj-c')
  // The chat tab restores from the persisted workspace; the run is still
  // live (30 s > reload time), so the row must come back working.
  const pill2 = paneFor(page, title).getByRole('button', { name: /^Subagents:/ })
  await expect(pill2).toHaveAccessibleName(/1 working/, { timeout: 60_000 })
  await page.screenshot({ path: `${OUT}/as0-spawn-reload.png` })
})

test('lane10 [BG_SHELL:4]+[BG_OPEN:4] rail shows 2 running then settled', async ({ page }) => {
  const title = 'as0 mixed'
  await launchChatTitled(page, title, '[BG_SHELL:4] [BG_OPEN:4]')
  const seg = backgroundSegment(page, title)
  await expect(seg).toHaveAccessibleName(/^Background commands: 2 running$/, {
    timeout: 20_000
  })
  await page.screenshot({ path: `${OUT}/as0-mixed.png` })
  await expect(seg).toHaveAccessibleName(/^Background commands: 2 ended$/, {
    timeout: 25_000
  })
})

test.describe('phone', () => {
  test.use({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true
  })

  /** A fresh project, so the phone launcher opens on a new chat. */
  async function registerProject(): Promise<{ id: string; name: string }> {
    const api: APIRequestContext = await request.newContext()
    const id = `e2e-proj-lane-${Math.random().toString(36).slice(2, 8)}`
    const name = `proj-lane-${id.slice(-4)}`
    const res = await api.post(`${E2E_BASE_URL}/projects`, {
      headers: {
        Authorization: `Bearer ${E2E_TOKEN}`,
        'content-type': 'application/json'
      },
      data: { id, name, path: `/tmp/${name}`, color: 'blue' }
    })
    await api.dispose()
    if (!res.ok()) throw new Error(`project registration failed: ${res.status()}`)
    return { id, name }
  }

  async function launchPhoneChat(page: Parameters<typeof chatTab>[0], prompt: string) {
    const launcher = page.getByRole('textbox', { name: 'Agent prompt' })
    const start = page.getByRole('button', { name: 'Start agent chat' })
    await expect(async () => {
      await launcher.focus()
      await page.keyboard.press('ControlOrMeta+A')
      await page.keyboard.insertText(prompt)
      await expect(start).toBeEnabled({ timeout: 2_500 })
    }).toPass({ timeout: 40_000 })
    await start.tap()
  }

  test('lane7 phone [BG_SHELL:8] rail segment', async ({ page }) => {
    const project = await registerProject()
    await page.goto(`${E2E_BASE_URL}/#token=${E2E_TOKEN}`)
    await page.waitForFunction(
      (token) => localStorage.getItem('termul.webAuthToken') === token,
      E2E_TOKEN
    )
    await page.goto(`${E2E_BASE_URL}/#/`)
    await launchPhoneChat(page, `as0 phone bg shell [BG_SHELL:8]`)
    const seg = page.getByRole('button', { name: /^Background commands: / })
    await expect(seg).toHaveAccessibleName(/^Background commands: 1 running$/, {
      timeout: 20_000
    })
    await page.screenshot({ path: `${OUT}/as0-bg-shell-phone.png` })
    await expect(seg).toHaveAccessibleName(/^Background commands: 1 ended$/, {
      timeout: 25_000
    })
    expect(project.id).toBeTruthy()
  })

  test('lane8 phone [SPAWN DURATION:6] folded row works then done', async ({ page }) => {
    const project = await registerProject()
    await page.goto(`${E2E_BASE_URL}/#token=${E2E_TOKEN}`)
    await page.waitForFunction(
      (token) => localStorage.getItem('termul.webAuthToken') === token,
      E2E_TOKEN
    )
    await page.goto(`${E2E_BASE_URL}/#/`)
    await launchPhoneChat(page, `as0 phone spawn [SPAWN:fake-longrun:[DURATION:6]]`)
    const pill = page.getByRole('button', { name: /^Subagents:/ })
    await expect(pill).toHaveAccessibleName(/1 working/, { timeout: 60_000 })
    await page.screenshot({ path: `${OUT}/as0-spawn-phone.png` })
    await expect(pill).toHaveAccessibleName(/1 done/, { timeout: 90_000 })
    expect(project.id).toBeTruthy()
  })
})
