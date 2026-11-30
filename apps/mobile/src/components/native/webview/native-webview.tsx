import { requireNativeView } from "expo"
import type * as React from "react"
import type { ViewProps } from "react-native"

import type { PageBridge } from "./bridge-queue"

/** iOS shares one native WebView between entries, which `SharedWebViewModule` sends messages to */
export const createEntryWebViewBridge = (): PageBridge<never> | undefined => undefined

export const NativeWebView: React.ComponentType<
  ViewProps & {
    onContentHeightChange?: (e: { nativeEvent: { height: number } }) => void
    onSeekAudio?: (e: { time: number }) => void
    url?: string
    bridge?: PageBridge<never>
  }
> = requireNativeView("FOSharedWebView")
