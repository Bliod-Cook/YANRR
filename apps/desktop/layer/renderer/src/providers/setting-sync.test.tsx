import type { UISettings } from "@follow/shared/settings/interface"
import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"

import { useUpdateDockBadge } from "./setting-sync"

const mocks = vi.hoisted(() => ({
  getOS: vi.fn(),
  inElectron: true,
  setPullsWhileHidden: vi.fn(),
}))

vi.mock("@follow/shared/constants", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@follow/shared/constants")>()),
  get IN_ELECTRON() {
    return mocks.inElectron
  },
}))

vi.mock("@follow/utils/utils", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@follow/utils/utils")>()),
  getOS: mocks.getOS,
}))

vi.mock("@follow/store/sync/sync-engine", () => ({
  syncEngine: { setPullsWhileHidden: mocks.setPullsWhileHidden },
}))

vi.mock("~/lib/auth", () => ({}))

vi.mock("~/lib/client", () => ({
  ipcServices: { dock: { setDockBadge: vi.fn() } },
}))

const DockBadge = ({ showDockBadge }: { showDockBadge: boolean }) => {
  useUpdateDockBadge({ showDockBadge } as UISettings)
  return null
}

describe("useUpdateDockBadge", () => {
  let root: Root

  beforeAll(() => {
    ;(
      globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
    ).IS_REACT_ACT_ENVIRONMENT = true
  })

  beforeEach(() => {
    mocks.setPullsWhileHidden.mockClear()
    root = createRoot(document.createElement("div"))
  })

  afterEach(() => {
    act(() => root.unmount())
  })

  const render = (showDockBadge: boolean) =>
    act(() => root.render(React.createElement(DockBadge, { showDockBadge })))

  // A window closed or minimized on macOS is only hidden, and its badge stays in the Dock
  it("keeps the unread counts fresh while hidden in the macOS app while it shows the badge", () => {
    mocks.inElectron = true
    mocks.getOS.mockReturnValue("macOS")

    render(true)
    expect(mocks.setPullsWhileHidden).toHaveBeenLastCalledWith(true)

    render(false)
    expect(mocks.setPullsWhileHidden).toHaveBeenLastCalledWith(false)
  })

  it.each([
    ["the macOS app without the badge", true, "macOS", false],
    ["the Windows app", true, "Windows", true],
    ["the Linux app", true, "Linux", true],
    ["the web app", false, "macOS", true],
  ])("leaves the pulls to the page's visibility in %s", (_, inElectron, os, showDockBadge) => {
    mocks.inElectron = inElectron
    mocks.getOS.mockReturnValue(os)

    render(showDockBadge)
    expect(mocks.setPullsWhileHidden).not.toHaveBeenCalled()
  })
})
