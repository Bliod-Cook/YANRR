import { resolveReaderTextColor } from "@follow/shared/settings/reader-style"
import { useEntry } from "@follow/store/entry/hooks"
import { useFeedById } from "@follow/store/feed/hooks"
import { useEntryTranslation } from "@follow/store/translation/hooks"
import { useEffect, useMemo, useRef, useState } from "react"
import { PixelRatio } from "react-native"

import { useImageProxy } from "@/src/atoms/image-proxy"
import { useActionLanguage, useGeneralSettingKey } from "@/src/atoms/settings/general"
import { useSpotlightSettingKey } from "@/src/atoms/settings/spotlight"
import { useUISettingKey } from "@/src/atoms/settings/ui"
import { useScreenIsAppeared } from "@/src/lib/navigation/bottom-tab/hooks"
import { serverEnv } from "@/src/lib/server-env"

import type { PageBridge } from "./bridge-queue"
import { prepareEntryRenderWebView } from "./index"
import type { WebViewEntry } from "./webview-manager"
import { createWebViewManager, WebViewManager } from "./webview-manager"

interface UseWebViewEntryOptions {
  entryId: string
  noMedia?: boolean
  showReadability?: boolean
  showTranslation?: boolean
  /** The entry's own WebView on Android; without it, the WebView iOS shares between entries */
  bridge?: Pick<PageBridge<never>, "dispatch">
}

/**
 * Hook to prepare the entry render WebView with proper cleanup and error handling
 * Ensures the WebView is only initialized once per component lifecycle
 */
export const usePrepareEntryRenderWebView = () => {
  const initializedRef = useRef(false)

  useEffect(() => {
    if (initializedRef.current) return

    try {
      prepareEntryRenderWebView()
      initializedRef.current = true
    } catch (error) {
      console.error("Failed to prepare entry render WebView:", error)
    }
  }, [])

  return initializedRef.current
}

/**
 * Custom hook to manage WebView entry content and settings
 * Handles all WebView JavaScript bridge calls in a centralized way
 */
export function useWebViewEntry({
  entryId,
  noMedia,
  showReadability,
  showTranslation,
  bridge,
}: UseWebViewEntryOptions) {
  const manager = useMemo(
    () => (bridge ? createWebViewManager(bridge.dispatch) : WebViewManager),
    [bridge],
  )
  const entry = useEntry(entryId, (state) => ({
    content: state.content,
    readabilityContent: state.readabilityContent,
    url: state.url,
    media: state.media,
    attachments: state.attachments,
    feedId: state.feedId,
  }))
  const siteUrl = useFeedById(entry?.feedId ?? undefined, (feed) => feed?.siteUrl)
  const language = useActionLanguage()
  const translationMode = useGeneralSettingKey("translationMode")
  const translation = useEntryTranslation({
    entryId,
    language,
    mode: translationMode,
    enabled: showTranslation ?? false,
  })

  // UI Settings
  const codeThemeLight = useUISettingKey("codeHighlightThemeLight")
  const codeThemeDark = useUISettingKey("codeHighlightThemeDark")
  const readerRenderInlineStyle = useUISettingKey("readerRenderInlineStyle")
  const spotlightRules = useSpotlightSettingKey("spotlights")
  const useSystemFontScaling = useUISettingKey("useSystemFontScaling")
  const customFontScale = useUISettingKey("fontScale")
  const useDifferentFontSizeForContent = useUISettingKey("useDifferentFontSizeForContent")
  const mobileContentFontSize = useUISettingKey("mobileContentFontSize")
  const readerFontFamily = useUISettingKey("readerFontFamily")
  const contentLineHeight = useUISettingKey("contentLineHeight")
  const readerTextColor = useUISettingKey("readerTextColor")

  useEffect(() => {
    const fontScale = useSystemFontScaling ? PixelRatio.getFontScale() : customFontScale
    manager.setRootFontSize(fontScale * 16)
  }, [manager, useSystemFontScaling, customFontScale])

  // Handle content-specific font size
  useEffect(() => {
    if (useDifferentFontSizeForContent) {
      manager.setRootFontSize(mobileContentFontSize)
    } else {
      // Reset to use the global font scaling
      const fontScale = useSystemFontScaling ? PixelRatio.getFontScale() : customFontScale
      manager.setRootFontSize(fontScale * 16)
    }
  }, [
    manager,
    useDifferentFontSizeForContent,
    mobileContentFontSize,
    useSystemFontScaling,
    customFontScale,
  ])

  const hasEntry = !!entry
  const entryContent = showReadability ? entry?.readabilityContent : entry?.content
  const translatedContent = showReadability ? translation?.readabilityContent : translation?.content
  const content = showTranslation ? translatedContent || entryContent : entryContent
  const url = entry?.url
  const media = entry?.media
  const attachments = entry?.attachments
  const entryInWebview = useMemo<WebViewEntry | null>(
    () => (hasEntry ? { content, url, siteUrl, media, attachments, spotlightRules } : null),
    [hasEntry, content, url, siteUrl, media, attachments, spotlightRules],
  )

  // Update WebView settings when dependencies change
  useEffect(() => {
    manager.setNoMedia(!!noMedia)
  }, [manager, noMedia])

  useEffect(() => {
    manager.setReaderRenderInlineStyle(readerRenderInlineStyle)
  }, [manager, readerRenderInlineStyle])

  useEffect(() => {
    manager.setCodeTheme(codeThemeLight, codeThemeDark)
  }, [manager, codeThemeLight, codeThemeDark])

  useEffect(() => {
    manager.setReaderStyle({
      fontFamily: readerFontFamily || "inherit",
      lineHeight: contentLineHeight,
      textColor: resolveReaderTextColor(readerTextColor),
    })
  }, [manager, readerFontFamily, contentLineHeight, readerTextColor])

  useEffect(() => {
    manager.setSpotlights(spotlightRules)
  }, [manager, spotlightRules])

  const imageProxyMode = useGeneralSettingKey("imageProxyMode")
  const imageProxyFallback = useGeneralSettingKey("imageProxyFallback")
  const imageProxy = useImageProxy()
  // Before the entry, so that its images load from the right place at once
  useEffect(() => {
    manager.setImageProxy({
      mode: imageProxyMode,
      proxy: imageProxy,
      serverUrl: serverEnv.API_URL,
      fallback: imageProxyFallback,
    })
  }, [manager, imageProxyMode, imageProxy, imageProxyFallback])

  // A screen pushed over this one shows its own entry in the WebView, which iOS shares between
  // screens, so the entry goes again once this screen shows again. A WebView of its own needs not.
  const isScreenAppeared = useScreenIsAppeared()
  const sendsEntry = !!bridge || isScreenAppeared
  useEffect(() => {
    if (sendsEntry) manager.setEntry(entryInWebview)
  }, [manager, entryInWebview, sendsEntry])

  return { isLoading: !entryContent }
}

/**
 * Hook for managing WebView mode switching (debug/normal)
 */
export function useWebViewMode() {
  const [mode, setMode] = useState<"normal" | "debug">("normal")
  const handleModeSwitch = (mode: "normal" | "debug") => {
    setMode(mode)
    if (mode === "debug") {
      WebViewManager.loadUrl("http://localhost:5173/")
    } else {
      const { htmlUrl } = require("./constants")
      WebViewManager.loadUrl(htmlUrl)
    }
  }

  return { handleModeSwitch, mode }
}
