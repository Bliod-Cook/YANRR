import { expect, it, vi } from "vitest"

import type { FollowAPI } from "../api-contract"
import { apiContext } from "../context"
import { entryActions } from "../modules/entry/store"
import { summaryActions, summarySyncService } from "../modules/summary/store"
import { translationActions, translationSyncService } from "../modules/translation/store"

vi.mock("@follow/database/db", async () =>
  (await import("@follow/database/test-db")).createTestDB(),
)
const seed = async (id: string, content: string) =>
  entryActions.upsertMany([
    {
      id,
      content,
      feedId: "feed-1",
      guid: id,
      read: false,
      insertedAt: new Date(),
      publishedAt: new Date(),
    },
  ])
it("regenerates the summary for rewritten text", async () => {
  const entryId = "501"
  const summary = vi
    .fn()
    .mockResolvedValueOnce({ code: 0, data: "Old" })
    .mockResolvedValueOnce({ code: 0, data: "New" })
  apiContext.provide({ ai: { summary } } as unknown as FollowAPI)
  const generate = () =>
    summarySyncService.generateSummary({ entryId, target: "content", actionLanguage: "zh-CN" })
  await seed(entryId, "<p>The shop is closed.</p>")
  expect(await generate()).toBe("Old")
  await seed(entryId, "<p>The shop is open.</p>")
  await summaryActions.hydrate()
  const result = await generate()

  expect(result).toBe("New")
})
it("stops serving translation for a changed article", async () => {
  const entryId = "502",
    language = "zh-CN",
    mode = "translation-only"
  const translationBatch = vi.fn(
    async () =>
      new Response(`${JSON.stringify({ id: entryId, data: { content: "<p>Open</p>" } })}\n`),
  )
  apiContext.provide({ ai: { translationBatch } } as unknown as FollowAPI)
  await seed(entryId, "<p>The shop is closed.</p>")
  await translationActions.upsertMany([
    {
      entryId,
      language,
      mode,
      title: null,
      description: null,
      content: "<p>Closed</p>",
      readabilityContent: null,
    },
  ])
  await seed(entryId, "<p>The shop is open.</p>")
  await translationActions.hydrate()
  await translationSyncService.generateTranslation({
    entryId,
    language,
    mode,
    target: "content",
    withContent: true,
  })
  const result = translationActions.getTranslation(entryId, language, mode)?.content

  expect(result).toBe("<p>Open</p>")
})
