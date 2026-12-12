import { SegmentGroup, SegmentItem } from "@follow/components/ui/segment/index.js"
import { useTranslation } from "react-i18next"

export type TranscriptTab = "content" | "transcript" | "source"

interface TranscriptToggleProps {
  value: TranscriptTab
  onToggle: (value: TranscriptTab) => void
  hasTranscript: boolean
  hasOriginal?: boolean
}

export const TranscriptToggle: React.FC<TranscriptToggleProps> = ({
  value,
  onToggle,
  hasTranscript,
  hasOriginal,
}) => {
  const { t } = useTranslation()
  if (!hasTranscript) return null

  return (
    <div className="mt-4 mb-6 flex items-center gap-2">
      <SegmentGroup
        value={value}
        onValueChanged={(tab) =>
          onToggle(tab === "source" || tab === "transcript" ? tab : "content")
        }
      >
        <SegmentItem value="content" label={t("entry_content.transcript.tab_content")} />
        <SegmentItem value="transcript" label={t("entry_content.transcript.tab_transcript")} />
        {hasOriginal && (
          <SegmentItem value="source" label={t("entry_content.transcript.tab_source")} />
        )}
      </SegmentGroup>
    </div>
  )
}
