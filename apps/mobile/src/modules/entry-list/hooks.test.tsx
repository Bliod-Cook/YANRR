// @vitest-environment happy-dom
import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import type { NativeScrollEvent, NativeSyntheticEvent } from "react-native"
import { afterEach, beforeEach, expect, test, vi } from "vitest"

import type { TimelineEntries } from "../screen/timeline-entries"
import { useEntryListViewability } from "./hooks"

const mocks = vi.hoisted(() => ({
  markEntriesAsRead: vi.fn(),
  settings: { scrollMarkUnread: true, renderMarkUnread: false } as Record<string, unknown>,
}))

vi.mock("@follow/store/entry/store", () => ({ debouncedFetchEntryContentByStream: vi.fn() }))
vi.mock("@follow/store/translation/hooks", () => ({ usePrefetchEntryTranslation: () => {} }))
vi.mock("@follow/store/unread/store", () => ({
  unreadSyncService: { markEntriesAsRead: mocks.markEntriesAsRead },
}))
vi.mock("@follow/store/user/hooks", () => ({ useIsLoggedIn: () => true }))
vi.mock("@/src/atoms/server-configs", () => ({ useAiEnabled: () => false }))
vi.mock("@/src/atoms/settings/general", () => ({
  useActionLanguage: () => "en",
  useGeneralSettingKey: (key: string) => mocks.settings[key],
}))

type Props = { entryIds: string[]; isFetching?: boolean; active?: boolean }
let viewability: ReturnType<typeof useEntryListViewability>
const Harness = ({ entryIds, isFetching = false, active }: Props) => {
  const entries = { entriesIds: entryIds, isFetching, isFetchingNextPage: false }
  viewability = useEntryListViewability({ entries: entries as TimelineEntries, active })
  return null
}

const list = ["a", "b", "c", "d", "e", "f", "g"]
let root: Root
const render = (props: Props) => act(() => root.render(<Harness {...props} />))
const report = (ids: string[]) =>
  act(() =>
    viewability.onViewableItemsChanged({ viewableItems: ids.map((key) => ({ key }) as never) }),
  )
const scrollTo = (y: number) =>
  viewability.onScroll({
    nativeEvent: { contentOffset: { x: 0, y } },
  } as NativeSyntheticEvent<NativeScrollEvent>)
const marked = () => mocks.markEntriesAsRead.mock.calls.map(([ids]) => ids)

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal("React", React)
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true)
  mocks.markEntriesAsRead.mockClear()
  mocks.settings.scrollMarkUnread = true
  root = createRoot(document.createElement("div"))
})
afterEach(async () => {
  await act(() => root.unmount())
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

test("marks the entries on screen after a refresh once the first scroll passes them", async () => {
  await render({ entryIds: list, isFetching: true })
  await report(["a", "b", "c"])
  await render({ entryIds: list })
  // Reported during the grace period after the refresh
  await report(["a", "b", "c"])
  await act(() => vi.advanceTimersByTime(1000))
  expect(marked()).toEqual([])

  scrollTo(300)
  await report(["c", "d", "e"])
  expect(marked()).toEqual([["a", "b"]])
})

test("marks the entries on screen when the list is active again and scrolled past them", async () => {
  await render({ entryIds: list })
  await report(["a", "b", "c"])
  await render({ entryIds: list, active: false })
  await report(["a", "b", "c"])
  await render({ entryIds: list, active: true })

  scrollTo(300)
  await report(["c", "d", "e"])
  expect(marked()).toEqual([["a", "b"]])
})

test("marks nothing for what moved or was shown while marking was paused or turned off", async () => {
  await render({ entryIds: list })
  scrollTo(200)
  await report(["c", "d", "e"])
  // Entries leaving the list make it jump during the grace period, past `c` and `d`
  const shortened = list.filter((id) => id !== "a" && id !== "b")
  await render({ entryIds: shortened })
  await report(["e", "f", "g"])
  await act(() => vi.advanceTimersByTime(1000))
  expect(marked()).toEqual([])

  // Scrolling back up, or with the setting off, marks nothing
  scrollTo(100)
  await report(["d", "e", "f"])
  mocks.settings.scrollMarkUnread = false
  await render({ entryIds: shortened })
  scrollTo(300)
  await report(["f", "g"])
  expect(marked()).toEqual([])

  // A page appended at the end moves nothing and pauses nothing
  mocks.settings.scrollMarkUnread = true
  await render({ entryIds: [...shortened, "h", "i"] })
  scrollTo(600)
  await report(["h", "i"])
  expect(marked()).toEqual([["f", "g"]])
})
