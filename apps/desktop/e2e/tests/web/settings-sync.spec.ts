import type { BrowserContext } from "@playwright/test"
import { expect, test } from "@playwright/test"

import { createTestAccount } from "../../support/account"
import {
  loginWithCredential,
  openSettings,
  openWebApp,
  registerWithCredential,
} from "../../support/app"
import { resolveDesktopE2EEnv } from "../../support/env"

const closeContextSafely = async (context: BrowserContext) => {
  try {
    await context.close()
  } catch (error) {
    if (error instanceof Error && error.message.includes("ENOENT")) {
      return
    }

    throw error
  }
}

const reloadWithUnreadOnly = async (
  page: Awaited<ReturnType<BrowserContext["newPage"]>>,
  apiURL: string,
  enabled: boolean,
) => {
  await expect
    .poll(
      async () =>
        page.evaluate(async (targetApiURL) => {
          const response = await fetch(`${targetApiURL}/settings`, {
            cache: "no-store",
            credentials: "include",
          })
          if (!response.ok) {
            return null
          }

          const payload = (await response.json().catch(() => null)) as {
            settings?: { general?: { unreadOnly?: boolean } }
          } | null
          return payload?.settings?.general?.unreadOnly ?? null
        }, apiURL),
      { timeout: 120_000 },
    )
    .toBe(enabled)

  await page.reload({ waitUntil: "domcontentloaded" })
  await openSettings(page)
}

test.describe("web multi-session sync", () => {
  test("syncs settings between two browser sessions", async ({ browser }) => {
    test.setTimeout(600_000)

    const env = resolveDesktopE2EEnv()
    const account = createTestAccount("web-sync")

    const contextA = await browser.newContext()
    const contextB = await browser.newContext()
    const pageA = await contextA.newPage()
    const pageB = await contextB.newPage()

    try {
      await openWebApp(pageA, env)
      await registerWithCredential(pageA, account)

      await openWebApp(pageB, env)
      await loginWithCredential(pageB, account)

      await openSettings(pageA)

      const unreadA = pageA.getByRole("switch", { name: "Show Unread Only" })
      const unreadB = pageB.getByRole("switch", { name: "Show Unread Only" })
      await test.step("session A change syncs to session B", async () => {
        await expect(unreadA).not.toBeChecked()
        await unreadA.click()
        await expect(unreadA).toBeChecked()
        await reloadWithUnreadOnly(pageB, env.apiURL, true)
        await expect(unreadB).toBeChecked()
      })

      await test.step("session B change syncs back to session A", async () => {
        await unreadB.click()
        await expect(unreadB).not.toBeChecked()
        await reloadWithUnreadOnly(pageA, env.apiURL, false)
        await expect(unreadA).not.toBeChecked()
      })
    } finally {
      await closeContextSafely(contextA)
      await closeContextSafely(contextB)
    }
  })
})
