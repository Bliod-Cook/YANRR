import { initializeDayjs } from "@follow/components/dayjs"
import { FeedViewType } from "@follow/constants"
import type { FollowAPI } from "@follow/store/api-contract"
import { apiContext } from "@follow/store/context"
import { useEntryStore } from "@follow/store/entry/store"
import type { EntryModel } from "@follow/store/entry/types"
import { useSubscriptionStore } from "@follow/store/subscription/store"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { Provider } from "jotai"
import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest"

import { AudioPlayer } from "~/atoms/player"
import { setServerConfigs } from "~/atoms/server-configs"
import { initializeDefaultGeneralSettings, setGeneralSetting } from "~/atoms/settings/general"
import { jotaiStore } from "~/lib/jotai"

import { ArticleLayout } from "./ArticleLayout"

// The auth client needs the API URL of a real build
vi.mock("~/lib/auth", () => ({}))
// happy-dom cannot host the shadow tree react-shadow creates
vi.mock("~/components/common/ShadowDOM", () => ({
  ShadowDOM: Object.assign(({ children }: { children: React.ReactNode }) => children, {
    useIsShadowDOM: () => false,
  }),
}))

const episode = {
  id: "episode-1",
  title: "Episode 1",
  url: "https://example.com/episode-1",
  content: "<p>01:30 Intro</p>",
  readabilityContent: null,
  description: null,
  guid: "episode-1",
  author: null,
  authorUrl: null,
  authorAvatar: null,
  insertedAt: new Date(),
  publishedAt: new Date(),
  media: null,
  categories: null,
  attachments: [{ url: "https://example.com/episode-1.mp3", mime_type: "audio/mpeg" }],
  extra: null,
  language: null,
  feedId: "feed-1",
  inboxHandle: null,
  read: false,
  settings: null,
} as EntryModel

describe("ArticleLayout", () => {
  let root: Root | null = null
  let host: HTMLElement | null = null

  beforeAll(() => {
    initializeDayjs()
    ;(globalThis as typeof globalThis & { React: typeof React }).React = React
    ;(
      globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true
  })

  afterEach(async () => {
    await act(async () => {
      root?.unmount()
    })
    host?.remove()
    root = null
    host = null
    useSubscriptionStore.setState({ data: {} })
    setServerConfigs(null)
    initializeDefaultGeneralSettings()
    vi.restoreAllMocks()
  })

  test("shows the AI summary when the server supports summaries without AI chat", async () => {
    setServerConfigs({ ai: true, push: false, registration: false })
    setGeneralSetting("summary", true)
    setGeneralSetting("actionLanguage", "en")
    useEntryStore.setState({ data: { [episode.id]: episode } })
    const client = new QueryClient()
    client.setQueryData(["summary", episode.id, "content", "en"], "An overview of the episode.")
    host = document.createElement("div")
    document.body.append(host)
    root = createRoot(host)

    await act(async () => {
      root?.render(
        <QueryClientProvider client={client}>
          <Provider store={jotaiStore}>
            <ArticleLayout entryId={episode.id} view={FeedViewType.Articles} />
          </Provider>
        </QueryClientProvider>,
      )
    })

    await act(async () => {
      await vi.dynamicImportSettled()
    })
    expect(host?.textContent).toContain("An overview of the episode.")
  })

  const renderEpisode = async (
    client: QueryClient,
    get: () => Promise<unknown>,
    create: () => Promise<unknown>,
  ) => {
    setServerConfigs({ ai: false, push: false, registration: false, transcription: true })
    useSubscriptionStore.setState({
      data: {
        "feed-1": {
          feedId: "feed-1",
          userId: "user",
          inboxId: null,
          view: FeedViewType.Audios,
          hideFromTimeline: null,
          title: null,
          category: null,
          createdAt: null,
          type: "feed",
        },
      },
    })
    apiContext.provide({ transcription: { get, create } } as unknown as FollowAPI)
    host = document.createElement("div")
    document.body.append(host)
    root = createRoot(host)
    await act(async () => {
      root?.render(
        <QueryClientProvider client={client}>
          <Provider store={jotaiStore}>
            <ArticleLayout entryId={episode.id} view={FeedViewType.Audios} />
          </Provider>
        </QueryClientProvider>,
      )
    })
    return host
  }

  test("hides the transcription action for unsupported audio", async () => {
    useEntryStore.setState({ data: { [episode.id]: episode } })
    const client = new QueryClient()
    const get = vi
      .fn()
      .mockResolvedValueOnce({ code: 0, data: null })
      .mockResolvedValue({ code: 0, data: { status: "unsupported" } })
    const create = vi.fn()
    const view = await renderEpisode(client, get, create)
    const button = () => view.querySelector<HTMLButtonElement>("button[data-transcribe]")
    await vi.waitFor(() => expect(button()).toBeTruthy())
    await act(async () => {
      await client.refetchQueries({ queryKey: ["transcription"] })
    })
    expect(get).toHaveBeenCalledTimes(2)
    await vi.waitFor(() => expect(button()).toBeNull())
    expect(create).not.toHaveBeenCalled()
  })

  test("only a manual request generates speaker turns and preserves their exact seek times", async () => {
    const srt = { url: "https://example.com/subtitles.srt", mime_type: "text/srt" }
    const client = new QueryClient()
    client.setQueryData(
      ["subtitles", srt.url],
      "1\n00:00:00,000 --> 00:00:03,000\nOriginal subtitles.",
    )
    client.setQueryDefaults(["subtitles"], { staleTime: Infinity })
    useEntryStore.setState({
      data: { [episode.id]: { ...episode, attachments: [...episode.attachments!, srt] } },
    })
    const get = vi.fn(async () => ({ code: 0, data: null }))
    const create = vi.fn(async () => ({
      code: 0,
      data: {
        status: "completed",
        durationMs: 4000,
        language: "en",
        segments: [
          { speaker: "A", startMs: 200, endMs: 1750, text: "Hello there." },
          { speaker: "B", startMs: 1850, endMs: 3400, text: "Hello again." },
        ],
      },
    }))
    const view = await renderEpisode(client, get, create)
    const button = () => view.querySelector<HTMLButtonElement>("button[data-transcribe]")
    await vi.waitFor(() => expect(button()).toBeTruthy())
    expect(get).toHaveBeenCalledWith(episode.id)
    expect(create).not.toHaveBeenCalled()
    await act(async () => {
      button()?.click()
    })
    expect(create).toHaveBeenCalledExactlyOnceWith({ entryId: episode.id, retry: false })
    await vi.waitFor(() => expect(host?.textContent).toContain("Hello again."))
    expect(
      [...view.querySelectorAll("[data-speaker]")].map((el) => el.getAttribute("data-speaker")),
    ).toEqual(["A", "B"])
    const mount = vi.spyOn(AudioPlayer, "mount").mockImplementation(() => {})
    await act(async () => {
      host?.querySelector<HTMLElement>('[data-speaker="B"]')?.click()
    })
    expect(mount).toHaveBeenCalledWith(
      expect.objectContaining({ entryId: episode.id, currentTime: 1.85 }),
    )
    const tabs = view.querySelectorAll<HTMLButtonElement>('[role="tab"]')
    expect(tabs).toHaveLength(3)
    await act(async () => {
      tabs[2]?.click()
    })
    expect(view.textContent).toContain("Original subtitles.")
  })

  test("seeks from a timestamp after a line break in an audio entry", async () => {
    useEntryStore.setState({
      data: {
        [episode.id]: { ...episode, content: "<p><strong>Chapters</strong><br>\n30:19 Intro</p>" },
      },
    })
    host = document.createElement("div")
    document.body.append(host)
    root = createRoot(host)

    await act(async () => {
      root?.render(
        <QueryClientProvider client={new QueryClient()}>
          <Provider store={jotaiStore}>
            <ArticleLayout entryId={episode.id} view={FeedViewType.Audios} />
          </Provider>
        </QueryClientProvider>,
      )
    })

    const timestamp = [...host.querySelectorAll("article span")].find(
      (span) => span.textContent?.trim() === "30:19",
    )
    expect(timestamp?.className).toContain("cursor-pointer")

    vi.spyOn(AudioPlayer, "mount").mockImplementation(() => {})
    const seek = vi.spyOn(AudioPlayer, "seek").mockImplementation(() => {})
    await act(async () => {
      timestamp?.dispatchEvent(new MouseEvent("click", { bubbles: true }))
      await vi.waitFor(() => expect(seek).toHaveBeenCalledWith(1819))
    })
  })
})
