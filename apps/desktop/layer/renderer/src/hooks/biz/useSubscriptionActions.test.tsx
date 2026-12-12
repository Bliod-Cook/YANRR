import type { SubscriptionModel } from "@follow/store/subscription/types"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import { afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest"

import { useBatchUpdateSubscription, useDeleteSubscription } from "./useSubscriptionActions"

const mocks = vi.hoisted(() => ({
  unsubscribe: vi.fn(),
  refresh: vi.fn(),
  batchUpdateSubscription: vi.fn(),
  toastWarning: vi.fn(),
  toastFetchError: vi.fn(),
}))

vi.mock("@follow/store/subscription/store", () => ({
  subscriptionSyncService: {
    unsubscribe: mocks.unsubscribe,
    refresh: mocks.refresh,
    batchUpdateSubscription: mocks.batchUpdateSubscription,
  },
}))

vi.mock("sonner", () => ({
  toast: {
    warning: mocks.toastWarning,
    success: vi.fn(),
    dismiss: vi.fn(),
  },
}))

vi.mock("~/lib/error-parser", () => ({
  toastFetchError: mocks.toastFetchError,
}))

vi.mock("./useNavigateEntry", () => ({
  navigateEntry: vi.fn(),
}))

vi.mock("./useRouteParams", () => ({
  getRouteParams: () => ({ feedId: undefined, view: 0 }),
}))

const subscription: SubscriptionModel = {
  feedId: "feed-1",
  inboxId: null,
  userId: "user-1",
  view: 0,
  hideFromTimeline: null,
  title: "My SSPAI",
  category: "Tech",
  createdAt: "2026-10-01T00:00:00.000Z",
  type: "feed",
}

let deleteSubscription: ReturnType<typeof useDeleteSubscription> | null = null
let batchUpdate: ReturnType<typeof useBatchUpdateSubscription> | null = null

const Probe = () => {
  deleteSubscription = useDeleteSubscription()
  batchUpdate = useBatchUpdateSubscription()
  return null
}

type UnfollowToast = {
  description: React.ReactElement<{ title: string }>
  action: { onClick: () => void }
  onAutoClose: () => void
  onDismiss: () => void
}

describe("useDeleteSubscription undo", () => {
  let root: Root | null = null
  let host: HTMLElement | null = null

  beforeAll(() => {
    ;(globalThis as typeof globalThis & { React: typeof React }).React = React
    ;(
      globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true
  })

  beforeEach(async () => {
    vi.clearAllMocks()
    mocks.refresh.mockResolvedValue(undefined)

    host = document.createElement("div")
    document.body.append(host)
    root = createRoot(host)
    const queryClient = new QueryClient()
    await act(async () => {
      root?.render(
        <QueryClientProvider client={queryClient}>
          <Probe />
        </QueryClientProvider>,
      )
    })
  })

  afterEach(async () => {
    await act(async () => {
      root?.unmount()
    })
    host?.remove()
    root = null
    host = null
    deleteSubscription = null
    batchUpdate = null
  })

  test("reports a category or view change the server rejects", async () => {
    const error = new Error("Server is down")
    mocks.batchUpdateSubscription.mockRejectedValue(error)

    await act(async () => {
      await batchUpdate
        ?.mutateAsync({ feedIdList: ["feed-1"], category: "Tech", view: 0 })
        .catch(() => {})
    })

    expect(mocks.toastFetchError).toHaveBeenCalledWith(error)
  })

  test.each([
    ["undo", subscription.title, false],
    ["close", null, true],
    ["timeout", subscription.title, true],
  ] as const)("resolves the pending unfollow on %s", async (action, title, remove) => {
    const feed = { id: "feed-1", title: "SSPAI" }
    mocks.unsubscribe.mockImplementationOnce(
      async (_id: string, confirm: (title: string) => Promise<boolean>) => {
        const pending = confirm(feed.title)
        const options = mocks.toastWarning.mock.calls.at(-1)?.[1] as UnfollowToast
        expect(options.description.props.title).toBe(title || feed.title)
        if (action === "undo") options.action.onClick()
        if (action === "timeout") options.onAutoClose()
        else options.onDismiss()
        const confirmed = await pending
        expect(confirmed).toBe(remove)
        return confirmed ? [feed] : []
      },
    )

    await act(async () => {
      await deleteSubscription?.mutateAsync({ subscription: { ...subscription, title } })
    })
    expect(mocks.unsubscribe).toHaveBeenCalledWith(subscription.feedId, expect.any(Function))
    expect(mocks.refresh).toHaveBeenCalledTimes(remove ? 1 : 0)
  })

  test("reports a failed unfollow", async () => {
    const error = new Error("Feed not found")
    mocks.unsubscribe.mockRejectedValueOnce(error)
    await act(async () => {
      await expect(deleteSubscription!.mutateAsync({ subscription })).rejects.toBe(error)
    })
    expect(mocks.toastFetchError).toHaveBeenCalledWith(error)
  })
})
