import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTrigger,
} from "@follow/components/ui/popover/index.js"
import type { useTranscription } from "@follow/store/entry/transcription"
import { cn } from "@follow/utils"
import { useId } from "react"
import { useTranslation } from "react-i18next"

export type TranscriptSource = "original" | "ai"

export function TranscriptionAction({
  transcription,
  hasSubtitles,
  onRun,
}: {
  transcription: ReturnType<typeof useTranscription>
  hasSubtitles: boolean
  onRun: () => void
}) {
  const { t } = useTranslation()
  const transcriptionNoteId = useId()
  if (!transcription.action) return null
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2" aria-live="polite">
      <button
        type="button"
        data-transcribe=""
        aria-describedby={transcription.note ? transcriptionNoteId : undefined}
        className={cn(
          "inline-flex items-center gap-1.5 rounded-full bg-accent/10 px-3 py-2 text-xs font-medium text-text",
          "transition-colors enabled:hover:bg-accent/15 enabled:active:bg-accent/20 disabled:text-text-secondary",
          "focus-visible:ring-2 focus-visible:ring-accent/50",
        )}
        disabled={transcription.busy}
        onClick={onRun}
      >
        <i
          aria-hidden="true"
          className={cn(
            "size-4 shrink-0 text-accent",
            transcription.busy
              ? "i-mgc-loading-3-cute-re motion-safe:animate-spin"
              : "i-mgc-voice-cute-re",
          )}
        />
        {hasSubtitles && transcription.action === "entry_content.transcript.generate"
          ? t("entry_content.transcript.generate_ai")
          : t(transcription.action)}
      </button>
      {transcription.note && (
        <p
          id={transcriptionNoteId}
          className="flex-1 basis-56 text-xs leading-relaxed text-balance text-text-secondary"
        >
          {t(transcription.note)}
        </p>
      )}
    </div>
  )
}

const sourceLabels = {
  original: "entry_content.transcript.tab_source",
  ai: "entry_content.transcript.ai",
} as const

export function TranscriptMenu({
  source,
  onSelect,
  action,
}: {
  source: TranscriptSource
  onSelect: (source: TranscriptSource) => void
  action: React.ReactNode
}) {
  const { t } = useTranslation()
  const title = t("entry_content.transcript.options")
  return (
    <Popover key={action ? "generate" : "sources"}>
      <PopoverTrigger asChild>
        <button
          type="button"
          title={title}
          className="flex h-8 min-w-8 items-center justify-center gap-1 rounded-lg px-2 text-xs text-text-secondary transition-colors hover:bg-fill-tertiary hover:text-text focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          {action ? (
            <i aria-hidden="true" className="i-mgc-more-1-cute-re size-5" />
          ) : (
            <>
              {t(sourceLabels[source])}
              <i aria-hidden="true" className="i-mgc-right-small-sharp size-4 rotate-90" />
            </>
          )}
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        aria-label={title}
        className={cn(
          "rounded-2xl border-accent/20 bg-background/95 shadow-lg backdrop-blur-2xl",
          action ? "w-72 max-w-[90vw] p-3" : "min-w-40 p-1.5",
        )}
      >
        {action ||
          (["original", "ai"] as const).map((option) => (
            <PopoverClose asChild key={option}>
              <button
                type="button"
                aria-pressed={source === option}
                className="flex w-full items-center justify-between gap-4 rounded-xl px-3 py-2 text-sm hover:bg-fill-tertiary focus-visible:bg-fill-tertiary"
                onClick={() => onSelect(option)}
              >
                {t(sourceLabels[option])}
                {source === option && (
                  <i aria-hidden="true" className="i-mgc-check-cute-re size-4 text-accent" />
                )}
              </button>
            </PopoverClose>
          ))}
      </PopoverContent>
    </Popover>
  )
}
