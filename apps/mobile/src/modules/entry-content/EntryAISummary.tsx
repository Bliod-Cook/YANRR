import { useEntry } from "@follow/store/entry/hooks"
import { SummaryGeneratingStatus } from "@follow/store/summary/enum"
import { usePrefetchSummary, useSummary, useSummaryStatus } from "@follow/store/summary/hooks"
import { useAtomValue } from "jotai"
import type { FC } from "react"
import { useCallback, useMemo } from "react"
import { useTranslation } from "react-i18next"

import { useServerConfigs } from "@/src/atoms/server-configs"
import { useActionLanguage, useGeneralSettingKey } from "@/src/atoms/settings/general"
import { ErrorBoundary } from "@/src/components/common/ErrorBoundary"
import { Text } from "@/src/components/ui/typography/Text"
import { renderMarkdown } from "@/src/lib/markdown"

import { AISummary } from "../ai/summary"
import { useEntryContentContext } from "./ctx"

const normalizeSummaryText = (source?: string | null) => {
  if (!source) return ""

  return source
    .replaceAll(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.trim())
    .join("\n")
    .replaceAll(/[ \t]+/g, " ")
    .replaceAll(/\n{3,}/g, "\n\n")
    .replaceAll(/\s+([，。！？；：])/g, "$1")
    .trim()
}

const looksLikeMarkdown = (source: string) => {
  return /(?:^|\n)\s{0,3}(?:#{1,6}\s|[-*+]\s|\d+\.\s|>\s|```)|\[[^\]]+\]\([^)]+\)|`[^`]+`|\*\*[^*]+\*\*|(?:^|\n)\s*[-*_]{3,}\s*(?:$|\n)|(?:^|\n)\|.+\|/m.test(
    source,
  )
}

export const EntryAISummary: FC<{
  entryId: string
}> = ({ entryId }) => {
  const { t } = useTranslation()
  const ctx = useEntryContentContext()
  const showReadability = useAtomValue(ctx.showReadabilityAtom)
  const showAISummaryOnce = useAtomValue(ctx.showAISummaryAtom)
  const serverConfigs = useServerConfigs()
  const summarySetting = useGeneralSettingKey("summary")
  const wantsAISummary = summarySetting || showAISummaryOnce
  const canRequestSummary = serverConfigs?.ai === true && wantsAISummary
  // Before the server configs arrive (e.g. an offline cold start), a cached summary is still shown
  const canShowCachedSummary = !serverConfigs && wantsAISummary
  const entry = useEntry(
    entryId,
    useCallback(
      (state) => {
        const target =
          showReadability && state.readabilityContent ? "readabilityContent" : "content"
        return {
          target,
        } as const
      },
      [showReadability],
    ),
  )
  const actionLanguage = useActionLanguage()
  const summary = useSummary(entryId, actionLanguage)
  const { error: summaryError, refetch: refetchSummary } = usePrefetchSummary({
    entryId,
    target: entry?.target || "content",
    actionLanguage,
    enabled: canRequestSummary,
  })
  const maybeMarkdown = showReadability
    ? summary?.readabilitySummary || summary?.summary
    : summary?.summary
  const normalizedSummary = useMemo(() => normalizeSummaryText(maybeMarkdown), [maybeMarkdown])
  const summaryToShow = useMemo(() => {
    if (!normalizedSummary) return null
    if (!looksLikeMarkdown(normalizedSummary)) return normalizedSummary
    return renderMarkdown(normalizedSummary)
  }, [normalizedSummary])
  const status = useSummaryStatus({
    entryId,
    actionLanguage,
    target: entry?.target || "content",
  })
  const handleRetry = useCallback(() => {
    refetchSummary()
  }, [refetchSummary])
  if (!canRequestSummary && !(canShowCachedSummary && summaryToShow)) return null
  return (
    <ErrorBoundary
      fallbackRender={() => (
        <Text className="text-[16px] leading-[24px] text-label">
          {t("ai.summary_render_error")}
        </Text>
      )}
    >
      <AISummary
        className="my-3"
        rawSummaryForCopy={normalizedSummary || undefined}
        summary={summaryToShow}
        pending={canRequestSummary && status === SummaryGeneratingStatus.Pending}
        error={canRequestSummary ? summaryError : null}
        onRetry={
          canRequestSummary && status === SummaryGeneratingStatus.Error ? handleRetry : undefined
        }
      />
    </ErrorBoundary>
  )
}
