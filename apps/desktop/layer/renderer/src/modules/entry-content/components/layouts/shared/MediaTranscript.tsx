import type { TranscriptSpeaker } from "@follow/store/api-contract"
import { useEntry } from "@follow/store/entry/hooks"
import { cn } from "@follow/utils"
import { formatDuration } from "@follow/utils/duration"
import { memo, useSyncExternalStore } from "react"
import { useTranslation } from "react-i18next"
import { useEventCallback } from "usehooks-ts"

import { AudioPlayer, useAudioPlayerAtomSelector } from "~/atoms/player"

import type { Cue } from "./useSubtitles"

function subscribeToPlayback(update: () => void) {
  const { audio } = AudioPlayer
  audio.addEventListener("timeupdate", update)
  return () => audio.removeEventListener("timeupdate", update)
}

interface MediaTranscriptProps {
  segments: Cue[]
  speakers?: Record<string, TranscriptSpeaker>
  entryId: string
  type: "subtitle" | "transcription"
}

export const MediaTranscript = ({ segments, speakers, entryId, type }: MediaTranscriptProps) => {
  const { t } = useTranslation()
  const audioUrl = useEntry(
    entryId,
    (entry) =>
      entry.attachments?.find((att) => att.mime_type?.startsWith("audio/") && att.url)?.url,
  )
  const seekable = type === "transcription" && !!audioUrl
  const currentMs = useAudioPlayerAtomSelector(
    (player) =>
      seekable && player.entryId === entryId ? Math.round((player.currentTime ?? 0) * 1000) : -1,
    [entryId, seekable],
  )

  // The persisted player clock only updates once a second. Subscribe at cue granularity.
  const activeIndex = useSyncExternalStore(subscribeToPlayback, () => {
    if (currentMs < 0) return -1
    const time =
      AudioPlayer.get().status === "playing"
        ? Math.round(AudioPlayer.audio.currentTime * 1000)
        : currentMs
    return segments.findIndex((cue) => time >= cue.startMs && time < cue.endMs)
  })

  const jump = useEventCallback((startMs: number) => {
    if (!audioUrl) return
    const player = AudioPlayer.get()
    const currentTime = startMs / 1000
    if (player.entryId === entryId) {
      AudioPlayer.seek(currentTime)
      if (player.status === "paused") AudioPlayer.play()
    } else {
      AudioPlayer.mount({ entryId, src: audioUrl, currentTime })
    }
  })

  if (!segments.length) {
    return (
      <div className="p-4 text-center text-text-secondary">
        {t("entry_content.transcript.empty")}
      </div>
    )
  }

  return (
    <div>
      {segments.map((cue, index) => (
        <TranscriptCue
          key={index}
          cue={cue}
          showSpeaker={!!cue.speaker && cue.speaker !== segments[index - 1]?.speaker}
          speaker={cue.speaker ? speakers?.[cue.speaker] : undefined}
          isActive={index === activeIndex}
          isPast={activeIndex < 0 ? currentMs >= cue.endMs : index < activeIndex}
          onJump={seekable ? jump : undefined}
        />
      ))}
    </div>
  )
}

const TranscriptCue = memo(
  ({
    cue,
    showSpeaker,
    speaker,
    isActive,
    isPast,
    onJump,
  }: {
    cue: Cue
    showSpeaker: boolean
    speaker?: TranscriptSpeaker
    isActive: boolean
    isPast: boolean
    onJump?: (startMs: number) => void
  }) => {
    const { t } = useTranslation()
    const Row = onJump ? "button" : "div"
    return (
      <>
        {showSpeaker && (
          <h3
            data-speaker={cue.speaker}
            className="mt-4 mb-1.5 flex items-center gap-2 pr-3 pl-4 text-[13px] font-semibold text-accent first:mt-0"
          >
            <i aria-hidden="true" className="i-mgc-voice-cute-re size-4" />
            <span className="truncate">
              {speaker?.name ?? t("entry_content.transcript.speaker", { speaker: cue.speaker })}
            </span>
            {speaker?.role && speaker.role !== "unknown" && (
              <span className="shrink-0 rounded-md bg-fill-tertiary px-1.5 py-0.5 text-[11px] leading-4 font-medium text-text-secondary">
                {t(`entry_content.transcript.${speaker.role}`)}
              </span>
            )}
            <span className="ml-1 h-px flex-1 bg-linear-to-r from-fill to-transparent" />
          </h3>
        )}
        <Row
          type={onJump ? "button" : undefined}
          title={onJump ? t("entry_content.transcript.jump_to_time") : undefined}
          onClick={onJump ? () => onJump(cue.startMs) : undefined}
          aria-current={isActive ? "true" : undefined}
          className={cn(
            "group flex w-full items-start gap-3 rounded-lg border-l-4 px-3 py-1.5 text-left transition-colors",
            onJump && "cursor-pointer focus-visible:ring-2 focus-visible:ring-accent/50",
            isActive
              ? "border-accent bg-accent/5 shadow-sm"
              : "border-transparent hover:bg-fill-tertiary",
            isPast && "opacity-75",
          )}
        >
          <span
            className={cn(
              "shrink-0 rounded-md px-2 py-1 font-mono text-xs leading-4",
              isActive ? "bg-accent/10 text-accent" : "text-text-secondary group-hover:text-text",
            )}
          >
            {formatDuration(cue.startMs / 1000) ?? "00:00"}
          </span>
          <span
            className={cn(
              "min-w-0 flex-1 text-sm leading-6 break-words whitespace-pre-line",
              isActive ? "font-medium text-text" : "text-text/80 group-hover:text-text",
            )}
          >
            {cue.text}
          </span>
          {onJump && (
            <span className="flex h-6 w-3.5 shrink-0 items-center justify-center">
              {isActive && (
                <span className="size-2 rounded-full bg-accent motion-safe:animate-pulse" />
              )}
            </span>
          )}
        </Row>
      </>
    )
  },
)
TranscriptCue.displayName = "TranscriptCue"
