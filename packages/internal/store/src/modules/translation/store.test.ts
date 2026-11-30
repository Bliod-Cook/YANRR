import { db } from "@follow/database/db"
import { TranslationService } from "@follow/database/services/translation"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import type { FollowAPI } from "../../api-contract"
import { apiContext } from "../../context"
import { useEntryStore } from "../entry/store"
import { translationActions, translationSyncService, useTranslationStore } from "./store"
import type { TranslationMode } from "./types"

vi.mock("@follow/database/db", async () =>
  (await import("@follow/database/test-db")).createTestDB(),
)

const entryId = "entry-1"
const translationBatch = vi.fn()

const translate = (mode: TranslationMode) =>
  translationSyncService.generateTranslation({ entryId, language: "ja", target: "content", mode })

// Requests are sent together once a second
const sendRequests = () => vi.advanceTimersByTimeAsync(1000)

describe("translationSyncService.generateTranslation", () => {
  beforeEach(async () => {
    vi.useFakeTimers()
    translationBatch.mockReset()
    useTranslationStore.setState({ data: {} })
    await TranslationService.reset()
    useEntryStore.setState({
      data: {
        [entryId]: {
          id: entryId,
          guid: entryId,
          title: "The weather is nice today, so we went for a walk in the park",
          insertedAt: new Date(),
          publishedAt: new Date(),
        },
      },
    })
    apiContext.provide({ ai: { translationBatch } } as unknown as FollowAPI)
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it("keeps the translations of one mode when another is asked for", async () => {
    translationBatch.mockImplementation(
      async ({ mode }: { mode: TranslationMode }) =>
        new Response(`${JSON.stringify({ id: entryId, data: { title: mode } })}\n`),
    )

    for (const mode of ["bilingual", "translation-only"] as const) {
      const translation = translate(mode)
      await sendRequests()
      await translation
    }

    expect(translationActions.getTranslation(entryId, "ja", "bilingual")?.title).toBe("bilingual")
    expect(translationActions.getTranslation(entryId, "ja", "translation-only")?.title).toBe(
      "translation-only",
    )
    const stored = await db.query.translationsTable.findMany()
    expect(stored.map(({ mode, title }) => [mode, title])).toEqual([
      ["bilingual", "bilingual"],
      ["translation-only", "translation-only"],
    ])
  })

  it("asks to translate each field not written in the language, whatever the entry's language", async () => {
    translationBatch.mockResolvedValue(new Response(""))
    useEntryStore.setState({
      data: {
        [entryId]: {
          ...useEntryStore.getState().data[entryId]!,
          language: "zh",
          content: "<p>今天天气很好，我们一起去公园散步，看到了很多盛开的花和快乐的孩子。</p>",
        },
      },
    })

    const translation = translationSyncService.generateTranslation({
      entryId,
      language: "zh-CN",
      withContent: true,
      target: "content",
      mode: "bilingual",
    })
    await sendRequests()
    await translation

    expect(translationBatch).toHaveBeenCalledWith(
      expect.objectContaining({ language: "zh-CN", fields: "title" }),
    )
  })

  it("asks to translate Chinese into Traditional Chinese, which detection cannot tell apart", async () => {
    translationBatch.mockResolvedValue(new Response(""))
    useEntryStore.setState({
      data: {
        [entryId]: {
          ...useEntryStore.getState().data[entryId]!,
          title: "今天天气很好，我们一起去公园散步，看到了很多盛开的花和快乐的孩子。",
        },
      },
    })

    const translation = translationSyncService.generateTranslation({
      entryId,
      language: "zh-TW",
      target: "content",
      mode: "bilingual",
    })
    await sendRequests()
    await translation

    expect(translationBatch).toHaveBeenCalledWith(
      expect.objectContaining({ language: "zh-TW", fields: "title" }),
    )
  })

  it("fails when the translation request fails", async () => {
    const error = new Error("Bad gateway")
    translationBatch.mockRejectedValue(error)

    const failed = expect(translate("bilingual")).rejects.toBe(error)
    await sendRequests()
    await failed
  })
})
