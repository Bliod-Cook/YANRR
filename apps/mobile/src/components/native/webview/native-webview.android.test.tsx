// @vitest-environment happy-dom
import { runInNewContext } from "node:vm"

import { WEBVIEW_BRIDGE_VERSION } from "@follow/shared/webview-bridge"
import * as React from "react"
import { act } from "react"
import { createRoot } from "react-dom/client"
import type { WebViewMessageEvent, WebViewProps } from "react-native-webview"
import type { Mock } from "vitest"
import { afterEach, beforeEach, expect, test, vi } from "vitest"

import { atEnd } from "./injected-js"
import { createEntryWebViewBridge, NativeWebView } from "./native-webview.android"

type MockPage = { injectJavaScript: Mock<(script: string) => void>; props: WebViewProps }

const mocks = vi.hoisted(() => ({ pages: [] as MockPage[] }))

vi.mock("@/src/lib/native", () => ({ openLink: vi.fn() }))
vi.mock("./constants", () => ({ htmlUrl: "file:///android_asset/html-renderer/index.html" }))
vi.mock("react-native-reanimated", () => ({}))
vi.mock("react-native-webview", async () => {
  const { useImperativeHandle, useState } = await import("react")
  return {
    default: function MockWebView(
      props: WebViewProps & { ref: React.Ref<Pick<MockPage, "injectJavaScript">> },
    ) {
      const [page] = useState(() => {
        const created: MockPage = { injectJavaScript: vi.fn(), props }
        mocks.pages.push(created)
        return created
      })
      page.props = props
      // The same handle for the WebView's life, as react-native-webview gives
      useImperativeHandle(props.ref, () => ({ injectJavaScript: page.injectJavaScript }), [page])
      return null
    },
  }
})

const readyMessage = JSON.stringify({
  type: "bridgeReady",
  payload: { version: WEBVIEW_BRIDGE_VERSION },
})
const sendFromPage = (page: MockPage, url: string, data: string) =>
  page.props.onMessage?.({ nativeEvent: { url, data } } as WebViewMessageEvent)

/** What reached the page's bridge, by running the scripts injected into it */
const dispatched = (page: MockPage) => {
  const dispatch = vi.fn()
  for (const [script] of page.injectJavaScript.mock.calls) {
    if (script !== atEnd) runInNewContext(script, { window: { __FO_BRIDGE__: { dispatch } } })
  }
  return dispatch.mock.calls
}

beforeEach(() => {
  vi.stubGlobal("React", React)
  vi.stubGlobal("__DEV__", false)
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true)
  mocks.pages = []
})
afterEach(() => vi.unstubAllGlobals())

test.each(["null", "file:///android_asset/html-renderer/index.html"])(
  "delivers queued article content after a local page handshake from %s",
  async (url) => {
    const root = createRoot(document.createElement("div"))
    const entry = { content: "<p>Article body</p>" }
    const bridge = createEntryWebViewBridge()
    try {
      await act(() => root.render(<NativeWebView bridge={bridge} />))
      const [page] = mocks.pages
      bridge.dispatch("setEntry", JSON.stringify(entry))
      expect(page!.injectJavaScript).not.toHaveBeenCalled()

      sendFromPage(page!, url, readyMessage)

      expect(page!.injectJavaScript).toHaveBeenCalledOnce()
      expect(dispatched(page!)).toEqual([["setEntry", entry]])
    } finally {
      await act(() => root.unmount())
    }
  },
)

test("ignores handshakes from remote article frames", async () => {
  const root = createRoot(document.createElement("div"))
  const bridge = createEntryWebViewBridge()
  try {
    await act(() => root.render(<NativeWebView bridge={bridge} />))
    const [page] = mocks.pages
    bridge.dispatch("setEntry", JSON.stringify({ content: "<p>Article body</p>" }))
    sendFromPage(page!, "https://player.example.com", readyMessage)
    expect(page!.injectJavaScript).not.toHaveBeenCalled()
  } finally {
    await act(() => root.unmount())
  }
})

test("keeps what each page reports to its own WebView, and the one below working once the top goes", async () => {
  const root = createRoot(document.createElement("div"))
  const bridgeA = createEntryWebViewBridge()
  const bridgeB = createEntryWebViewBridge()
  const a = <NativeWebView key="a" bridge={bridgeA} />
  try {
    await act(() => root.render([a]))
    const [pageA] = mocks.pages
    bridgeA.dispatch("setEntry", '"A"')
    sendFromPage(pageA!, "null", readyMessage)

    // B is pushed over A
    await act(() => root.render([a, <NativeWebView key="b" bridge={bridgeB} />]))
    const pageB = mocks.pages[1]!
    bridgeB.dispatch("setEntry", '"B"')
    pageA!.props.onLoadEnd?.({} as never)
    sendFromPage(pageA!, "null", readyMessage)
    expect(pageA!.injectJavaScript).toHaveBeenCalledWith(atEnd)
    expect(pageB.injectJavaScript).not.toHaveBeenCalled()

    // B goes before its page is ready; A, still mounted and ready, takes what comes next
    await act(() => root.render([a]))
    sendFromPage(pageB, "null", readyMessage)
    bridgeA.dispatch("setEntry", '"A, readable"')
    expect(dispatched(pageA!)).toEqual([
      ["setEntry", "A"],
      ["setEntry", "A"],
      ["setEntry", "A, readable"],
    ])
    expect(pageB.injectJavaScript).not.toHaveBeenCalled()
  } finally {
    await act(() => root.unmount())
  }
})
