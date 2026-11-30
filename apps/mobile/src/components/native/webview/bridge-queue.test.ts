import { describe, expect, it } from "vitest"

import { createPageBridge } from "./bridge-queue"

const setup = () => {
  const sent: string[] = []
  const bridge = createPageBridge<string>((page, type, payload) =>
    sent.push(`${page}>${type}:${payload}`),
  )
  return { bridge, sent }
}

describe("createPageBridge", () => {
  it("holds settings until the page's bridge is ready, then sends the latest of each", () => {
    const { bridge, sent } = setup()
    bridge.attach("a")

    bridge.dispatch("setRootFontSize", "16")
    bridge.dispatch("setRootFontSize", "20")
    bridge.dispatch("setReaderStyle", "{}")
    expect(sent).toEqual([])

    bridge.ready("a")
    expect(sent).toEqual(["a>setRootFontSize:20", "a>setReaderStyle:{}"])
  })

  it("sends at once while the bridge is ready", () => {
    const { bridge, sent } = setup()
    bridge.attach("a")
    bridge.ready("a")

    bridge.dispatch("setNoMedia", "true")

    expect(sent).toEqual(["a>setNoMedia:true"])
  })

  it("sends the latest of each again when the page reloads", () => {
    const { bridge, sent } = setup()
    bridge.attach("a")
    bridge.ready("a")
    bridge.dispatch("setCodeTheme", "{}")
    bridge.dispatch("setRootFontSize", "18")

    bridge.ready("a")
    expect(sent).toEqual([
      "a>setCodeTheme:{}",
      "a>setRootFontSize:18",
      "a>setCodeTheme:{}",
      "a>setRootFontSize:18",
    ])
  })

  it("keeps everything for the WebView made next, and nothing for the one gone", () => {
    const { bridge, sent } = setup()
    const detach = bridge.attach("a")
    bridge.ready("a")
    bridge.dispatch("setEntry", "A")
    detach()

    bridge.dispatch("setRootFontSize", "18")
    bridge.attach("b")
    bridge.ready("a")
    expect(sent).toEqual(["a>setEntry:A"])

    bridge.ready("b")
    expect(sent.slice(1)).toEqual(["b>setEntry:A", "b>setRootFontSize:18"])
  })
})
