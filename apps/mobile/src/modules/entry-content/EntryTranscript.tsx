import { useTranscription } from "@follow/store/entry/transcription"
import { formatDuration } from "@follow/utils/duration"
import { useState } from "react"
import { useTranslation } from "react-i18next"
import { Pressable, View } from "react-native"

import { useServerConfigs } from "@/src/atoms/server-configs"
import { Text } from "@/src/components/ui/typography/Text"

import { seekEntry } from "../player/seek-entry"

export function EntryTranscript({ entryId }: { entryId: string }) {
  const { t } = useTranslation()
  const { action, note, run, busy, segments, speakers } = useTranscription(
    entryId,
    useServerConfigs()?.transcription === true,
  )
  const [open, setOpen] = useState(false)
  if (action) {
    return (
      <View className="mb-3">
        <Pressable
          accessibilityRole="button"
          className="self-start py-2"
          disabled={busy}
          onPress={() => {
            run()
            setOpen(true)
          }}
        >
          <Text className="font-medium text-link">{t(action)}</Text>
        </Pressable>
        {note && <Text className="text-xs text-secondary-label">{t(note)}</Text>}
      </View>
    )
  }
  if (!segments) return null
  return (
    <View className="mb-3">
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        className="self-start py-2"
        onPress={() => setOpen(!open)}
      >
        <Text className="font-medium text-link">
          {t(open ? "entry_content.transcript.hide" : "entry_content.transcript.tab_transcript")}
        </Text>
      </Pressable>
      {open && segments.length === 0 && (
        <Text className="text-secondary-label">{t("entry_content.transcript.empty")}</Text>
      )}
      {open &&
        segments.map((segment, i) => {
          const speaker = speakers?.[segment.speaker]
          return (
            <Pressable
              key={`${segment.startMs}:${i}`}
              className="gap-1 py-2"
              accessibilityRole="button"
              accessibilityHint={t("entry_content.transcript.jump_to_time")}
              onPress={() => void seekEntry(entryId, segment.startMs / 1000)}
            >
              <Text className="text-sm font-medium text-link">
                {formatDuration(segment.startMs / 1000) ?? "00:00"}
                {segment.speaker !== segments[i - 1]?.speaker && (
                  <>
                    {" · "}
                    {speaker?.name ??
                      t("entry_content.transcript.speaker", { speaker: segment.speaker })}
                    {speaker?.role && speaker.role !== "unknown" && (
                      <Text className="text-xs text-secondary-label">
                        {"  "}
                        {t(`entry_content.transcript.${speaker.role}`)}
                      </Text>
                    )}
                  </>
                )}
              </Text>
              <Text className="text-base text-label">{segment.text}</Text>
            </Pressable>
          )
        })}
    </View>
  )
}
