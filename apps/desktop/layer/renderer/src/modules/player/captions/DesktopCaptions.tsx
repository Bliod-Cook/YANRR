import { cn } from "@follow/utils"
import { useEffect, useMemo, useState, useSyncExternalStore } from "react"
import { createPortal } from "react-dom"
import { useTranslation } from "react-i18next"

import { AudioPlayer, useAudioPlayerAtomSelector } from "~/atoms/player"
import { ipcServices } from "~/lib/client"
import { useEpisodeTranscript } from "~/modules/entry-content/components/layouts/shared/useEpisodeTranscript"

import { captionCues, currentCaption } from "../caption-cues"
import { panelStyles, speakerColors } from "./styles"

function subscribe(update: () => void) {
  const { audio } = AudioPlayer
  audio.addEventListener("timeupdate", update)
  audio.addEventListener("seeked", update)
  return () => {
    audio.removeEventListener("timeupdate", update)
    audio.removeEventListener("seeked", update)
  }
}

function CaptionButton({
  label,
  icon,
  onClick,
}: {
  label: string
  icon: string
  onClick: () => void
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      className="center size-8 rounded-lg text-white/85 transition-colors hover:bg-fill hover:text-white focus-visible:ring-2 focus-visible:ring-accent"
      onClick={onClick}
    >
      <i className={cn("size-[18px]", icon)} />
    </button>
  )
}

const sizes = ["text-[21px]", "text-[24px]", "text-[18px]"]
// Keep a faint hit surface while unlocked so the entire header remains draggable.
const opacities = [0.08, 0.36, 0.72]

function CaptionPanel({
  entryId,
  lock,
  close,
  locked,
}: {
  entryId: string
  locked: boolean
  lock: () => void
  close: () => void
}) {
  const { t } = useTranslation()
  const { segments, speakers, loadingSubtitles, transcription } = useEpisodeTranscript(entryId)
  const playing = useAudioPlayerAtomSelector((v) => v.status === "playing")
  const [size, setSize] = useState(0)
  const [opacity, setOpacity] = useState(0)
  const cues = useMemo(() => captionCues(segments ?? []), [segments])
  const colors = useMemo(() => {
    const bySpeaker = new Map<string, string>()
    for (const { speaker } of cues) {
      if (speaker && !bySpeaker.has(speaker)) {
        bySpeaker.set(speaker, speakerColors[bySpeaker.size % speakerColors.length]!)
      }
    }
    return bySpeaker
  }, [cues])
  const index = useSyncExternalStore(subscribe, () =>
    currentCaption(cues, Math.round(AudioPlayer.audio.currentTime * 1000)),
  )
  const id = cues[index]?.speaker
  const hasSpeakers = colors.size > 0
  const speaker = id ? speakers?.[id] : undefined
  const speakerName = (speakerId: string) =>
    speakers?.[speakerId]?.name ?? t("entry_content.transcript.speaker", { speaker: speakerId })
  const message =
    loadingSubtitles || transcription.loading
      ? "words.loading"
      : transcription.busy
        ? "entry_content.transcript.processing"
        : transcription.note === "entry_content.transcript.unavailable"
          ? transcription.note
          : "entry_content.transcript.empty"

  return (
    <section
      className="group m-3 flex h-[198px] flex-col overflow-hidden rounded-2xl px-7 py-3 text-white"
      style={panelStyles(locked ? 0 : opacities[opacity]!)}
    >
      <header className="flex h-8 shrink-0 items-center gap-2">
        <div className="flex h-full min-w-0 flex-1 items-center gap-2 text-accent drag-region">
          {!hasSpeakers && !locked && (
            <>
              <i className="i-mgc-voice-cute-re size-5 shrink-0 drop-shadow-md" />
              <span className="truncate text-lg font-bold">{t("player.captions")}</span>
            </>
          )}
        </div>
        {!locked && (
          <div className="flex items-center gap-0.5 rounded-xl bg-black/65 px-1 opacity-0 transition-opacity group-hover:opacity-100 has-focus-visible:opacity-100">
            <CaptionButton
              label={t(playing ? "player.pause" : "player.play")}
              icon={playing ? "i-mgc-pause-cute-fi" : "i-mgc-play-cute-fi"}
              onClick={() => AudioPlayer.togglePlayAndPause()}
            />
            <CaptionButton
              label={t("player.captions_font")}
              icon="i-mingcute-font-size-line"
              onClick={() => setSize((size + 1) % sizes.length)}
            />
            <CaptionButton
              label={t("player.captions_opacity")}
              icon="i-mingcute-brightness-line"
              onClick={() => setOpacity((opacity + 1) % opacities.length)}
            />
            <CaptionButton
              label={t("player.captions_lock")}
              icon="i-mingcute-lock-line"
              onClick={lock}
            />
            <CaptionButton
              label={t("player.captions_close")}
              icon="i-mgc-close-cute-re"
              onClick={close}
            />
          </div>
        )}
      </header>
      <div className="relative flex-1 [clip-path:inset(0_-24px_-10px)]">
        {!cues.length && <div className="flex h-full items-center">{t(message)}</div>}
        {id && (
          <aside
            key={id}
            className={cn(
              "absolute top-10 left-0 flex w-1/4 flex-col gap-0.5 pr-[34px] text-right drag-region",
              "motion-safe:transition-opacity motion-safe:duration-200 motion-safe:starting:opacity-0",
              colors.get(id),
            )}
          >
            <span className="line-clamp-2 text-lg leading-tight font-bold text-balance break-words">
              {speakerName(id)}
            </span>
            {speaker?.role && speaker.role !== "unknown" && (
              <span className="text-sm font-medium text-white/90">
                {t(`entry_content.transcript.${speaker.role}`)}
              </span>
            )}
          </aside>
        )}
        {[-1, 0, 1].map((offset) => {
          const cue = cues[index + offset]
          if (!cue) return null
          const current = offset === 0
          const otherSpeaker = cue.speaker !== id ? cue.speaker : undefined
          const color = cue.speaker ? colors.get(cue.speaker) : "text-accent"
          return (
            <button
              type="button"
              key={`${index + offset}:${cue.startMs}`}
              aria-current={current || undefined}
              title={t("entry_content.transcript.jump_to_time")}
              className={cn(
                "absolute top-0 right-0 flex items-start text-left transition-[translate,height,color,opacity] duration-250 ease-out focus-visible:ring-1 focus-visible:ring-accent motion-reduce:transition-none",
                hasSpeakers ? "left-1/4" : "left-0",
                current
                  ? "h-[68px] translate-y-10 text-white"
                  : "h-10 text-white/65 hover:text-white",
                offset === -1 &&
                  "motion-safe:starting:-translate-y-10 motion-safe:starting:opacity-0",
                offset === 1 &&
                  "translate-y-[108px] motion-safe:starting:translate-y-[148px] motion-safe:starting:opacity-0",
              )}
              onClick={() => {
                AudioPlayer.seek(cue.startMs / 1000)
                if (AudioPlayer.get().status === "paused") AudioPlayer.play()
              }}
            >
              {(current || cue.speaker) && (
                <span
                  aria-hidden="true"
                  className={cn(
                    "absolute -left-5 rounded-full bg-current shadow-sm shadow-black/60 motion-safe:transition-[height,opacity] motion-safe:duration-250",
                    current ? "h-8 w-1" : "h-4 w-[3px] opacity-80",
                    color,
                  )}
                />
              )}
              {otherSpeaker && (
                <span
                  className={cn(
                    "absolute right-full flex w-1/3 items-start justify-end gap-1.5 pr-[34px] text-right text-[15px] leading-tight font-bold",
                    "motion-safe:transition-opacity motion-safe:delay-200 motion-safe:duration-100 motion-safe:starting:opacity-0",
                    offset === -1 && "opacity-90",
                    color,
                  )}
                >
                  {offset === 1 && (
                    <i className="i-mgc-arrow-right-circle-cute-fi size-[18px] shrink-0 drop-shadow-md" />
                  )}
                  <span className="line-clamp-2 text-balance break-words">
                    {speakerName(otherSpeaker)}
                  </span>
                </span>
              )}
              {/* Keep the final line breaks while scaling the preview to 15px. */}
              <span
                key={size}
                className={cn(
                  sizes[size],
                  "line-clamp-2 w-full origin-top-left leading-tight font-medium text-balance break-words motion-safe:transition-[scale] motion-safe:duration-250 motion-safe:ease-out",
                  !current && "scale-[calc(15px/1em)]",
                )}
              >
                {cue.text}
              </span>
            </button>
          )
        })}
      </div>
    </section>
  )
}

function openPanel(name: string, title: string) {
  const target = window.open("about:blank", name)
  if (!target) return null
  const doc = target.document
  doc.title = title
  const root = doc.documentElement
  root.dataset.theme = "dark"
  root.classList.add("dark")
  const theme = getComputedStyle(document.documentElement)
  for (const key of ["--fo-a", "--fo-font-family", "--pointer"]) {
    root.style.setProperty(key, theme.getPropertyValue(key))
  }
  root.style.background = doc.body.style.background = "transparent"
  for (const node of document.head.querySelectorAll('style, link[rel="stylesheet"]')) {
    doc.head.append(node.cloneNode(true))
  }
  return target
}

export function DesktopCaptions({ entryId }: { entryId: string }) {
  const { t } = useTranslation()
  const [panel, setPanel] = useState<Window | null>(null)
  const [locked, setLocked] = useState(false)
  useEffect(() => {
    if (!panel) return
    const reset = () => {
      setPanel(null)
      setLocked(false)
    }
    const close = () => panel.close()
    panel.addEventListener("pagehide", reset)
    window.addEventListener("pagehide", close)
    return () => {
      window.removeEventListener("pagehide", close)
      panel.removeEventListener("pagehide", reset)
      close()
    }
  }, [panel])

  const lock = async (value: boolean) => {
    await ipcServices?.app.setCaptionsLocked(value)
    setLocked(value)
  }
  const toggle = async () => {
    if (locked) return lock(false)
    if (panel) return panel.close()
    const name = await ipcServices?.app.prepareCaptions()
    if (name) setPanel(openPanel(name, t("player.captions")))
  }
  const label = locked
    ? "player.captions_unlock"
    : panel
      ? "player.captions_close"
      : "player.captions"

  return (
    <>
      <button
        type="button"
        title={t(label)}
        aria-label={t(label)}
        aria-pressed={!!panel}
        className={cn(
          "center size-6 rounded-md hover:bg-material-ultra-thick",
          panel ? "text-accent" : "text-text-secondary",
        )}
        onClick={toggle}
      >
        <i className={cn("size-4", locked ? "i-mingcute-lock-line" : "i-mingcute-subtitle-line")} />
      </button>
      {panel &&
        createPortal(
          <CaptionPanel
            entryId={entryId}
            lock={() => lock(true)}
            locked={locked}
            close={() => panel.close()}
          />,
          panel.document.body,
        )}
    </>
  )
}
