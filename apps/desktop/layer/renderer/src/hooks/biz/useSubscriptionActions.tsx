import { Kbd } from "@follow/components/ui/kbd/Kbd.js"
import { subscriptionSyncService } from "@follow/store/subscription/store"
import type { SubscriptionModel } from "@follow/store/subscription/types"
import { useMutation } from "@tanstack/react-query"
import { useHotkeys } from "react-hotkeys-hook"
import { Trans, useTranslation } from "react-i18next"
import { toast } from "sonner"

import { toastFetchError } from "~/lib/error-parser"

import { navigateEntry } from "./useNavigateEntry"
import { getRouteParams } from "./useRouteParams"

export const useDeleteSubscription = ({ onSuccess }: { onSuccess?: () => void } = {}) => {
  const { t } = useTranslation()

  return useMutation({
    mutationFn: async ({
      subscription,
      feedIdList,
    }: {
      subscription?: SubscriptionModel
      feedIdList?: string[]
    }) => {
      if (feedIdList) {
        await subscriptionSyncService.unsubscribe(feedIdList)
        toast.success(t("notify.unfollow_feed_many"))
        return
      }

      if (!subscription) return

      // Hiding is reversible. Deleting the subscription would also delete its read history.
      const removed = await subscriptionSyncService.unsubscribe(
        subscription.feedId,
        (title) =>
          new Promise<boolean>((resolve) => {
            const undo = () => {
              resolve(false)
              toast.dismiss(toastId)
            }
            const toastId = toast.warning("", {
              duration: 3000,
              onAutoClose: () => resolve(true),
              onDismiss: () => resolve(true),
              description: <UnfollowInfo title={subscription.title || title || ""} undo={undo} />,
              action: {
                label: (
                  <span className={"flex items-center gap-1 px-1"}>
                    {t("words.undo")}
                    <Kbd className="inline-flex items-center border border-border bg-transparent bg-none text-white">
                      $mod+Z
                    </Kbd>
                  </span>
                ),
                onClick: undo,
              },
            })
          }),
      )
      if (removed.length) void subscriptionSyncService.refresh()
    },

    onSuccess: (_) => {
      onSuccess?.()
    },
    onError: (error) => {
      toastFetchError(error)
    },
    onMutate(variables) {
      if (getRouteParams().feedId === variables.subscription?.feedId) {
        navigateEntry({
          feedId: null,
          entryId: null,
          view: getRouteParams().view,
        })
      }
    },
  })
}

const UnfollowInfo = ({ title, undo }: { title: string; undo: () => void }) => {
  useHotkeys("ctrl+z,meta+z", undo, {
    preventDefault: true,
  })
  return (
    <span className="font-medium text-text">
      <Trans
        ns="app"
        i18nKey="notify.unfollow_feed"
        components={{
          FeedItem: <i className="mr-px font-semibold">{title}</i>,
        }}
      />
    </span>
  )
}

export const useBatchUpdateSubscription = () => {
  return useMutation({
    mutationFn: async ({
      feedIdList,
      category,
      view,
    }: {
      feedIdList: string[]
      category?: string | null
      view: number
    }) => {
      await subscriptionSyncService.batchUpdateSubscription({
        category,
        feedIds: feedIdList,
        view,
      })
    },
    // The store rolls the change back
    onError: (error) => {
      toastFetchError(error)
    },
  })
}
