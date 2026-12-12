import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest"

import { CurrentModalContext } from "../modal/stacked/context"
import { PreviewMediaContent } from "./PreviewMediaContent"

const { download } = vi.hoisted(() => ({ download: vi.fn() }))
vi.mock("@follow/shared/constants", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@follow/shared/constants")>()),
  IN_ELECTRON: true,
}))
vi.mock("~/lib/client", () => ({ ipcServices: { app: { download } } }))
vi.mock("~/hooks/biz/useImageSrc", async () => {
  const { useProxiedImageSrc } = await import("@follow/utils/image-proxy")
  return {
    useImageSrc: (src: string) =>
      useProxiedImageSrc(src, {
        mode: "all",
        fallback: true,
        proxy: { url: "https://proxy.test", key: "fixture" },
        serverUrl: "https://api.test",
      }),
  }
})
describe("PreviewMediaContent", () => {
  let root: Root | null = null
  let container: HTMLElement | null = null

  beforeAll(() => {
    ;(globalThis as typeof globalThis & { React: typeof React }).React = React
    ;(
      globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true
  })

  afterEach(async () => {
    await act(async () => root?.unmount())
    container?.remove()
  })

  const renderPreview = async () => {
    const dismiss = vi.fn()
    container = document.createElement("div")
    document.body.append(container)
    root = createRoot(container)
    await act(async () => {
      root!.render(
        <CurrentModalContext
          value={{
            dismiss,
            setClickOutSideToDismiss: () => {},
            setHasUnsavedChanges: () => {},
            ref: { current: null },
            modalElementRef: { current: null },
            getIndex: () => 0,
          }}
        >
          <PreviewMediaContent media={[{ url: "https://example.com/photo.jpg", type: "photo" }]} />
        </CurrentModalContext>,
      )
    })
    const image = container.querySelector("img")!
    // The zoomable stage around the image, which takes the clicks that miss it
    const stage = container.querySelector(".react-transform-component")!
    return { dismiss, image, stage }
  }

  const press = async (target: Element) => {
    await act(async () => {
      target.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }))
    })
  }
  const click = async (target: Element) => {
    await act(async () => {
      target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }))
    })
  }

  test("the save action uses the successfully loaded fallback", async () => {
    const { image } = await renderPreview()
    expect(image.src).toContain("https://proxy.test")
    await act(async () => {
      image.dispatchEvent(new Event("error"))
    })
    const shown = container!.querySelector("img")!
    expect(shown.src).toBe("https://example.com/photo.jpg")
    await act(async () => {
      shown.dispatchEvent(new Event("load"))
    })
    await click(container!.querySelector(".i-mgc-download-2-cute-re")!)

    expect(download).toHaveBeenCalledWith(shown.src, shown.src)
  })

  test("fits a small image to a share of the screen", async () => {
    const { image } = await renderPreview()

    Object.defineProperties(image, { naturalWidth: { value: 300 }, naturalHeight: { value: 200 } })
    await act(async () => {
      image.dispatchEvent(new Event("load"))
    })

    // 85% of the screen's width, or of its height for a screen wider than the image
    expect(image.style.width).toBe("85vw")
    expect(image.style.maxWidth).toBe("127.5vh")
  })

  test("closes on a click beside the image", async () => {
    const { dismiss, stage } = await renderPreview()

    await press(stage)
    await click(stage)

    expect(dismiss).toHaveBeenCalledOnce()
  })

  test("stays open when a press on the image is released beside it", async () => {
    const { dismiss, image, stage } = await renderPreview()

    // Panning a zoomed image and letting go off the image clicks the stage
    await press(image)
    await click(stage)

    expect(dismiss).not.toHaveBeenCalled()
  })
})
