import { useTypeScriptHappyCallback } from "@follow/hooks/shared"
import type { PageToAppMessage } from "@follow/shared/webview-bridge"
import type * as React from "react"
import { useCallback, useRef } from "react"
import type { ViewProps } from "react-native"
import { runOnJS, runOnUI } from "react-native-reanimated"
import type { WebViewMessageEvent, WebViewNavigation, WebViewProps } from "react-native-webview"
import WebView from "react-native-webview"

import { openLink } from "@/src/lib/native"

import { useLightboxControls } from "../../ui/lightbox/lightboxState"
import type { PageBridge } from "./bridge-queue"
import { createPageBridge } from "./bridge-queue"
import { assertBridgeVersion } from "./bridge-version"
import { htmlUrl } from "./constants"
import { atEnd, atStart } from "./injected-js"

type WebViewRef = WebView<WebViewProps>

const sendToPage = (webview: WebViewRef, type: string, payload?: string) => {
  const payloadExpr = payload != null ? `JSON.parse(${JSON.stringify(payload)})` : "null"
  webview.injectJavaScript(
    `;(function(){try{if(window.__FO_BRIDGE__&&typeof window.__FO_BRIDGE__.dispatch==='function'){window.__FO_BRIDGE__.dispatch(${JSON.stringify(
      type,
    )}, ${payloadExpr});}}catch(e){}})();`,
  )
}

/** Each entry on Android has its own WebView, made again as the entry's view changes */
export const createEntryWebViewBridge = (): PageBridge<WebViewRef> => createPageBridge(sendToPage)

// The page loads from the app's files; any other page a link leads to opens outside the app
const onShouldStartLoadWithRequest = ({ url }: WebViewNavigation) => {
  if (url.startsWith("file:")) return true
  openLink(url)
  return false
}

// WebMessageListener reports a local file's origin as "null"; the legacy bridge sends its URL.
const isFromPage = (e: WebViewMessageEvent) =>
  e.nativeEvent.url === "null" || e.nativeEvent.url.startsWith("file:")

export const NativeWebView: React.ComponentType<
  ViewProps & {
    onContentHeightChange?: (e: { nativeEvent: { height: number } }) => void
    onSeekAudio?: (e: { time: number }) => void
    url?: string
    /** Where the entry's messages for the page come from */
    bridge?: PageBridge<WebViewRef>
  }
> = ({ onContentHeightChange, onSeekAudio, bridge }) => {
  const { openLightbox } = useLightboxControls()
  // What the page reports concerns this WebView only
  const webviewRef = useRef<WebViewRef | null>(null)
  const attachWebView = useCallback(
    (webview: WebViewRef | null) => {
      if (!webview) return
      webviewRef.current = webview
      const detach = bridge?.attach(webview)
      return () => {
        detach?.()
        webviewRef.current = null
      }
    },
    [bridge],
  )
  const onLoadEnd = useCallback(() => {
    webviewRef.current?.injectJavaScript(atEnd)
  }, [])

  return (
    <WebView<WebViewProps>
      ref={attachWebView}
      style={styles.webview}
      containerStyle={styles.webviewContainer}
      source={{ uri: htmlUrl }}
      // Open chrome://inspect/#devices, or Development menu on Safari to debug the WebView.
      // https://github.com/react-native-webview/react-native-webview/blob/master/docs/Debugging.md#debugging-webview-contents
      webviewDebuggingEnabled={__DEV__}
      sharedCookiesEnabled
      originWhitelist={["*"]}
      allowUniversalAccessFromFileURLs
      // startInLoadingState
      allowsBackForwardNavigationGestures
      allowsFullscreenVideo
      injectedJavaScriptBeforeContentLoaded={atStart}
      // setSupportMultipleWindows={false}
      onOpenWindow={(e) => {
        const { targetUrl } = e.nativeEvent
        if (targetUrl) {
          openLink(targetUrl)
        }
      }}
      onShouldStartLoadWithRequest={onShouldStartLoadWithRequest}
      onLoadEnd={onLoadEnd}
      onMessage={useTypeScriptHappyCallback(
        (e: WebViewMessageEvent) => {
          if (!isFromPage(e)) return
          try {
            const parsed = JSON.parse(e.nativeEvent.data) as PageToAppMessage
            switch (parsed.type) {
              case "bridgeReady": {
                assertBridgeVersion(parsed.payload?.version)
                if (webviewRef.current) bridge?.ready(webviewRef.current)
                return
              }
              case "setContentHeight": {
                onContentHeightChange?.({
                  nativeEvent: { height: parsed.payload },
                })
                return
              }
              case "previewImage": {
                const { imageUrls, index } = parsed.payload
                runOnUI(() => {
                  "worklet"
                  // const rect = measureHandle(aviHandle)
                  runOnJS(openLightbox)({
                    images: imageUrls.map((url) => ({
                      uri: url,
                      dimensions: null,
                      thumbUri: url,
                      thumbDimensions: null,
                      thumbRect: null,
                      type: "image",
                    })),
                    index,
                  })
                })()
                return
              }
              case "audio:seekTo": {
                const { time } = parsed.payload
                if (typeof time !== "number") {
                  console.warn("Failed to seek audio! Invalid time", time)
                  return
                }
                onSeekAudio?.({ time })
                break
              }
              // No default
            }
          } catch (error) {
            console.warn("[webview] could not handle a message from the page", error)
          }
        },
        [bridge, onContentHeightChange, onSeekAudio, openLightbox],
      )}
    />
  )
}

const styles = {
  // https://github.com/react-native-webview/react-native-webview/issues/318#issuecomment-503979211
  webview: { backgroundColor: "transparent" },
  webviewContainer: { width: "100%", backgroundColor: "transparent" },
} as const
