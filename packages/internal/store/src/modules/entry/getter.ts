import { FeedViewType } from "@follow/constants"

import { createSingleArgGetter, createStaticGetter } from "../../lib/helper"
import { useSubscriptionStore } from "../subscription/store"
import { getInboxStoreId } from "../subscription/utils"
import { useEntryStore } from "./store"

export const getEntry = (id: string) => {
  return useEntryStore.getState().data[id]
}

function sortEntryIdsByPublishDate(a: string, b: string) {
  const entryA = getEntry(a)
  const entryB = getEntry(b)
  if (!entryA || !entryB) return 0
  return entryB.publishedAt.getTime() - entryA.publishedAt.getTime()
}

// Utility functions for creating getters
type StateType = ReturnType<typeof useEntryStore.getState>
const getState = () => useEntryStore.getState()

// Store selector functions (for React hooks)
export const getHasEntrySelector = (state: StateType) => (id: string) => {
  return !!state.data[id]
}

export const getEntryIdsByViewSelector = (state: StateType) => (view: FeedViewType) => {
  const { feedIdByView, data } = useSubscriptionStore.getState()
  const ids: string[] = []
  for (const feedId of feedIdByView[view] ?? []) {
    if (data[feedId]?.hideFromTimeline) continue
    for (const id of state.entryIdByFeed[feedId] ?? []) ids.push(id)
  }
  if (view === FeedViewType.All || view === FeedViewType.Articles) {
    for (const [inbox, messages] of Object.entries(state.entryIdByInbox)) {
      if (!data[getInboxStoreId(inbox)]) continue
      for (const id of messages) ids.push(id)
    }
  }
  return ids.sort(sortEntryIdsByPublishDate)
}

export const getEntryIdsByFeedIdSelector =
  (state: StateType) => (feedId: string | undefined | null) => {
    if (!feedId) return null
    const ids = state.entryIdByFeed[feedId]
    if (!ids) return null
    return Array.from(ids).sort((a, b) => sortEntryIdsByPublishDate(a, b))
  }

export const getEntryIdsByFeedIdsSelector =
  (state: StateType) => (feedIds: string[] | undefined) => {
    const ids = feedIds?.flatMap((feedId) => Array.from(state.entryIdByFeed[feedId] || []))
    if (!ids) return null
    return Array.from(ids).sort((a, b) => sortEntryIdsByPublishDate(a, b))
  }

export const getEntryIdsByInboxIdSelector = (state: StateType) => (inboxId: string | undefined) => {
  if (!inboxId) return null
  const ids = state.entryIdByInbox[inboxId]
  if (!ids) return null
  return Array.from(ids).sort((a, b) => sortEntryIdsByPublishDate(a, b))
}

export const getEntryIsInboxSelector = (state: StateType) => (entryId: string) => {
  const entry = state.data[entryId]
  if (!entry) return false
  return !!entry.inboxHandle
}

// Static getters for use outside React components
export const hasEntry = createSingleArgGetter(getState, getHasEntrySelector)
export const getEntryIdsByView = createStaticGetter(getState, getEntryIdsByViewSelector)
export const getEntryIdsByFeedId = createSingleArgGetter(getState, getEntryIdsByFeedIdSelector)
export const getEntryIdsByFeedIds = createSingleArgGetter(getState, getEntryIdsByFeedIdsSelector)
export const getEntryIdsByInboxId = createSingleArgGetter(getState, getEntryIdsByInboxIdSelector)
export const isEntryInbox = createSingleArgGetter(getState, getEntryIsInboxSelector)
