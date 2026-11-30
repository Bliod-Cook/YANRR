// @vitest-environment happy-dom
import { runInNewContext } from "node:vm"

import { WEBVIEW_BRIDGE_VERSION } from "@follow/shared/webview-bridge"
import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import type { WebViewMessageEvent, WebViewProps } from "react-native-webview"
import type { Mock } from "vitest"
import { afterEach, beforeEach, expect, test, vi } from "vitest"

import { EntryContentWebView } from "./EntryContentWebView"
import { atEnd } from "./injected-js"

type MockPage = { injectJavaScript: Mock<(script: string) => void>; props: WebViewProps }

const mocks = vi.hoisted(() => ({
  pages: [] as MockPage[],
  entries: {} as Record<string, { content?: string; url?: string }>,
  ui: {} as Record<string, unknown>,
  toggleMode: undefined as (() => void) | undefined,
}))

// As Metro resolves them on Android
vi.mock("./native-webview", () => vi.importActual("./native-webview.android"))
vi.mock("./index", () => vi.importActual("./index.android"))
vi.mock("./constants", () => ({ htmlUrl: "file:///android_asset/html-renderer/index.html" }))
vi.mock("./DebugPanel", () => ({
  DebugPanel: ({ onModeToggle }: { onModeToggle: () => void }) => {
    mocks.toggleMode = onModeToggle
    return null
  },
}))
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
vi.mock("react-native", () => {
  const Passthrough = ({ children }: { children?: React.ReactNode }) => children
  return {
    Dimensions: { get: () => ({ width: 400, height: 800 }) },
    PixelRatio: { getFontScale: () => 1 },
    Pressable: Passthrough,
    StyleSheet: { create: (styles: unknown) => styles },
    View: Passthrough,
  }
})
vi.mock("react-native-reanimated", () => ({
  runOnJS: (fn: unknown) => fn,
  runOnUI: (fn: unknown) => fn,
}))
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }))
vi.mock("@gorhom/portal", () => ({ Portal: () => null }))
vi.mock("@rntp/player", () => ({ default: {} }))
vi.mock("@follow/store/entry/getter", () => ({ getEntry: () => undefined }))
vi.mock("@follow/store/feed/getter", () => ({ getFeedById: () => undefined }))
vi.mock("@follow/store/entry/hooks", () => ({
  useEntry: (id: string, select: (entry: object) => unknown) =>
    mocks.entries[id] ? select(mocks.entries[id]) : undefined,
}))
vi.mock("@follow/store/feed/hooks", () => ({ useFeedById: () => undefined }))
vi.mock("@follow/store/translation/hooks", () => ({ useEntryTranslation: () => undefined }))
vi.mock("@/src/atoms/image-proxy", () => ({ useImageProxy: () => null }))
vi.mock("@/src/atoms/settings/general", () => ({
  useActionLanguage: () => "en",
  useGeneralSettingKey: () => undefined,
}))
vi.mock("@/src/atoms/settings/spotlight", () => {
  const spotlights: never[] = []
  return { useSpotlightSettingKey: () => spotlights }
})
vi.mock("@/src/atoms/settings/ui", () => ({ useUISettingKey: (key: string) => mocks.ui[key] }))
vi.mock("@/src/lib/navigation/bottom-tab/hooks", () => ({ useScreenIsAppeared: () => true }))
vi.mock("@/src/lib/server-env", () => ({ serverEnv: { API_URL: "https://yanrr.example.com" } }))
vi.mock("@/src/lib/native", () => ({ openLink: vi.fn() }))
vi.mock("@/src/lib/player", () => ({ player: {} }))
vi.mock("@/src/modules/entry-content/external-url", () => ({ useEntryExternalUrl: () => null }))
vi.mock("@/src/modules/player/artwork", () => ({ getEntryArtwork: () => undefined }))
vi.mock("../../ui/lightbox/lightboxState", () => ({
  useLightboxControls: () => ({ openLightbox: vi.fn() }),
}))
vi.mock("../../ui/loading/PlatformActivityIndicator", () => ({
  PlatformActivityIndicator: () => null,
}))
vi.mock("../../ui/typography/Text", () => ({ Text: () => null }))

const ready = (page: MockPage) =>
  page.props.onMessage?.({
    nativeEvent: {
      url: "null",
      data: JSON.stringify({ type: "bridgeReady", payload: { version: WEBVIEW_BRIDGE_VERSION } }),
    },
  } as WebViewMessageEvent)

/** What reached the page's bridge, by running the scripts injected into it */
const dispatched = (page: MockPage) => {
  const dispatch = vi.fn()
  for (const [script] of page.injectJavaScript.mock.calls) {
    if (script !== atEnd) runInNewContext(script, { window: { __FO_BRIDGE__: { dispatch } } })
  }
  return dispatch.mock.calls as [string, unknown][]
}
const lastOf = (page: MockPage, type: string) =>
  dispatched(page).findLast(([sent]) => sent === type)?.[1]

let root: Root
beforeEach(() => {
  vi.stubGlobal("React", React)
  vi.stubGlobal("__DEV__", true)
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true)
  vi.spyOn(console, "warn").mockImplementation(() => {})
  mocks.pages = []
  mocks.entries = { a: { content: "<p>A</p>" }, b: { content: "<p>B</p>" } }
  mocks.ui = { fontScale: 1, contentLineHeight: 1.6 }
  root = createRoot(document.createElement("div"))
})
afterEach(async () => {
  await act(() => root.unmount())
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

test("gives each new WebView of an entry its content and settings", async () => {
  await act(() => root.render(<EntryContentWebView entryId="a" />))
  const [first] = mocks.pages
  ready(first!)
  expect(lastOf(first!, "setEntry")).toMatchObject({ content: "<p>A</p>" })

  // The WebView is made again for the other mode, with nothing else changed
  await act(() => mocks.toggleMode?.())
  const second = mocks.pages[1]!
  ready(second)
  expect(dispatched(second)).toEqual(dispatched(first!))

  // or once the content was missing for a while
  mocks.entries.a = {}
  await act(() => root.render(<EntryContentWebView entryId="a" isContentPending={false} />))
  expect(mocks.pages).toHaveLength(2)
  mocks.entries.a = { content: "<p>A again</p>" }
  await act(() => root.render(<EntryContentWebView entryId="a" />))
  const third = mocks.pages[2]!
  ready(third)
  expect(lastOf(third, "setEntry")).toMatchObject({ content: "<p>A again</p>" })
  expect(lastOf(third, "setRootFontSize")).toBe(16)
})

test("keeps an entry below another to its own content, with the settings changed meanwhile", async () => {
  // Made anew for each render, so that the settings are read again as their atoms would have them
  const a = () => <EntryContentWebView key="a" entryId="a" />
  const b = () => <EntryContentWebView key="b" entryId="b" noMedia />
  await act(() => root.render([a()]))
  const pageA = mocks.pages[0]!
  ready(pageA)
  const sentToA = dispatched(pageA).length

  // B is pushed over A, and has no WebView while its content is missing
  mocks.entries.b = {}
  await act(() =>
    root.render([
      a(),
      <EntryContentWebView key="b" entryId="b" noMedia isContentPending={false} />,
    ]),
  )
  expect(mocks.pages).toHaveLength(1)
  expect(dispatched(pageA).slice(sentToA)).toEqual([])

  mocks.entries.b = { content: "<p>B</p>" }
  await act(() => root.render([a(), b()]))
  const pageB = mocks.pages[1]!
  ready(pageB)
  mocks.ui.fontScale = 1.5
  await act(() => root.render([a(), b()]))
  expect(lastOf(pageB, "setRootFontSize")).toBe(24)
  expect(lastOf(pageB, "setNoMedia")).toBe(true)
  expect(lastOf(pageB, "setEntry")).toMatchObject({ content: "<p>B</p>" })

  // B goes
  await act(() => root.render([a()]))
  expect(lastOf(pageA, "setRootFontSize")).toBe(24)
  expect(lastOf(pageA, "setNoMedia")).toBe(false)
  expect(lastOf(pageA, "setEntry")).toMatchObject({ content: "<p>A</p>" })
})
