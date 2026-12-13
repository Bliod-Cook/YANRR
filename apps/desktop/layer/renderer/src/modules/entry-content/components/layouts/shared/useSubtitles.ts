import type { TranscriptSegment } from "@follow/store/api-contract"
import { useEntry } from "@follow/store/entry/hooks"
import { useQuery } from "@tanstack/react-query"

export type Cue = Omit<TranscriptSegment, "speaker"> & { speaker?: string }

function timeMs(stamp: string) {
  const [clock, fraction] = stamp.split(/[,.]/)
  const seconds = clock!.split(":").reduce((total, part) => total * 60 + Number(part), 0)
  return seconds * 1000 + Number((fraction ?? "").padEnd(3, "0"))
}

// Preserve each publisher-provided cue and its exact timing, including in English.
function parseSubtitles(srt: string) {
  const segments: Cue[] = []
  for (const block of srt.trim().split(/\r?\n\s*\n/)) {
    const [index, range, ...lines] = block.split(/\r?\n/)
    if (!index || !/^\d+$/.test(index.trim()) || !range) continue
    const match = range.match(
      /^(\d{1,2}:\d{2}:\d{2}(?:[,.]\d{1,3})?)\s*-->\s*(\d{1,2}:\d{2}:\d{2}(?:[,.]\d{1,3})?)(?:\s|$)/,
    )
    const text = lines.join("\n").trim()
    if (!match || !text) continue
    const startMs = timeMs(match[1]!)
    const endMs = timeMs(match[2]!)
    if (startMs < endMs) segments.push({ startMs, endMs, text })
  }
  return segments.length ? segments : undefined
}

/** The SRT subtitles the feed attached to the entry */
export const useSubtitles = (entryId: string) => {
  const subtitleUrl = useEntry(
    entryId,
    (state) => state.attachments?.find((attachment) => attachment.mime_type === "text/srt")?.url,
  )

  return useQuery({
    queryKey: ["subtitles", subtitleUrl],
    queryFn: async () => {
      const response = await fetch(subtitleUrl!)
      if (!response.ok) throw new Error(`${response.status} ${response.statusText}`)
      return response.text()
    },
    select: parseSubtitles,
    enabled: !!subtitleUrl,
  })
}
