import { FeedViewType } from "@follow/constants"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { api } from "../../context"
import { useSubscriptionByFeedId } from "../subscription/hooks"
import { useEntry } from "./hooks"

/** Opening an episode only reads status. Automatic submissions are handled by server rules. */
export function useTranscription(entryId: string, offered: boolean) {
  const entry = useEntry(entryId, (e) => ({
    feedId: e.feedId,
    audio: e.attachments?.find((a) => a.mime_type?.startsWith("audio/") && a.url)?.url,
  }))
  const subscription = useSubscriptionByFeedId(entry?.feedId)
  const enabled = offered && subscription?.view === FeedViewType.Audios && !!entry?.audio
  const client = useQueryClient()
  const queryKey = [
    "transcription",
    { userId: subscription?.userId, entryId, audio: entry?.audio },
  ] as const
  const query = useQuery({
    queryKey,
    enabled,
    queryFn: async () => (await api().transcription.get(entryId)).data,
    refetchInterval: ({ state: { data } }) =>
      data?.status === "processing" || (data?.status === "completed" && data.speakersPending)
        ? 4000
        : false,
    retry: false,
  })
  const create = useMutation({
    mutationKey: queryKey,
    mutationFn: async ({ key, retry }: { key: typeof queryKey; retry: boolean }) => {
      await client.cancelQueries({ queryKey: key })
      return (await api().transcription.create({ entryId: key[1].entryId, retry })).data
    },
    retry: false,
    onSuccess: (data, { key }) => client.setQueryData(key, data),
    // A lost POST response does not mean the job was lost.
    onError: (_, { key }) => client.invalidateQueries({ queryKey: key }),
  })
  const data = enabled ? query.data : undefined
  const busy = create.isPending || data?.status === "processing"
  const failedRead = query.isError && data?.status !== "completed"
  const action =
    !enabled || query.isPending || data?.status === "completed" || data?.status === "unsupported"
      ? null
      : failedRead
        ? "entry_content.transcript.check"
        : busy
          ? "entry_content.transcript.processing"
          : data
            ? "entry_content.transcript.retry"
            : "entry_content.transcript.generate"
  const note = failedRead
    ? "entry_content.transcript.unavailable"
    : busy
      ? null
      : data?.status === "uncertain"
        ? "entry_content.transcript.uncertain"
        : "entry_content.transcript.notice"
  return {
    action,
    note,
    busy: failedRead ? query.isFetching : busy,
    loading: enabled && query.isPending,
    run: () => {
      if (failedRead) {
        void query.refetch()
      } else if (action && !busy) {
        create.mutate({
          key: queryKey,
          retry: data?.status === "failed" || data?.status === "uncertain",
        })
      }
    },
    segments: data?.status === "completed" ? data.segments : undefined,
    speakers: data?.status === "completed" ? data.speakers : undefined,
  } as const
}
