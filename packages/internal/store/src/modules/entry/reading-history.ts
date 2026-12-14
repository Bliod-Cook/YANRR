import { useEffect } from "react"

import { api } from "../../context"
import { entryActions } from "./store"

/** How long an entry stays open before it counts as read rather than skimmed past */
export const ENTRY_OPENED_AFTER_MS = 3000

/** Inbox views acknowledge a revision without adding the article to MCP reading history. */
export const useRecordEntryOpened = (
  entryId: string | undefined,
  enabled: boolean,
  revision?: number | null,
) => {
  useEffect(() => {
    if (!entryId || !enabled || revision === 1) return
    const timer = setTimeout(() => {
      if (revision) {
        api()
          .seenInboxRevision({ entryId, revision })
          .then(() => entryActions.acknowledgeRevision(entryId, revision))
          .catch(() => {})
        return
      }
      api()
        .readingHistory.opened({ entryId })
        .catch(() => {})
    }, ENTRY_OPENED_AFTER_MS)
    return () => clearTimeout(timer)
  }, [entryId, enabled, revision])
}
