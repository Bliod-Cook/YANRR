import { useTranscription } from "@follow/store/entry/transcription"
import { atom, useAtom } from "jotai"

import { useServerCapability } from "~/atoms/server-configs"

import type { TranscriptSource } from "./TranscriptMenu"
import { useSubtitles } from "./useSubtitles"

// The article and the floating player can display the same episode independently.
const aiSources = atom(new Set<string>())

export function useEpisodeTranscript(entryId: string) {
  const { data: subtitles, isLoading: loadingSubtitles } = useSubtitles(entryId)
  const transcription = useTranscription(entryId, useServerCapability("transcription"))
  const [preferred, setPreferred] = useAtom(aiSources)
  const source = preferred.has(entryId) ? "ai" : "original"
  const segments =
    source === "ai" ? (transcription.segments ?? subtitles) : (subtitles ?? transcription.segments)
  const select = (next: TranscriptSource) => {
    if (!subtitles) return
    setPreferred((previous) => {
      const updated = new Set(previous)
      if (next === "ai") updated.add(entryId)
      else updated.delete(entryId)
      return updated
    })
  }
  return {
    subtitles,
    loadingSubtitles,
    transcription,
    segments,
    select,
    source,
    speakers: segments === transcription.segments ? transcription.speakers : undefined,
  } as const
}
