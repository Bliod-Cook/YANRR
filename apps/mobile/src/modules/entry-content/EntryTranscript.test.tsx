// @vitest-environment happy-dom
import * as React from "react"
import { act } from "react"
import { createRoot } from "react-dom/client"
import { expect, test, vi } from "vitest"

import { EntryTranscript } from "./EntryTranscript"

const seek = vi.hoisted(() => vi.fn())
vi.mock("../player/seek-entry", () => ({ seekEntry: seek }))
vi.mock("@/src/atoms/server-configs", () => ({ useServerConfigs: () => ({ transcription: true }) }))
vi.mock("@follow/store/entry/transcription", () => ({
  useTranscription: () => ({
    speakers: { A: { name: "Maggie Wang", role: "guest" } },
    segments: [
      { speaker: "A", startMs: 3170, endMs: 4100, text: "Hey!" },
      { speaker: "A", startMs: 4200, endMs: 5100, text: "How are you?" },
      { speaker: "B", startMs: 5400, endMs: 6500, text: "Good." },
    ],
  }),
}))
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }))
vi.mock("react-native", () => ({
  Pressable: ({ children, onPress }: { children: React.ReactNode; onPress: () => void }) => (
    <button onClick={onPress}>{children}</button>
  ),
  View: "div",
}))
vi.mock("@/src/components/ui/typography/Text", () => ({ Text: "span" }))

test("expands a saved transcript and seeks within the right episode", async () => {
  vi.stubGlobal("React", React)
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true)
  const host = document.createElement("div")
  const root = createRoot(host)
  try {
    await act(async () => root.render(<EntryTranscript entryId="episode" />))
    expect(host.textContent).not.toContain("Hey!")
    await act(async () => host.querySelector("button")?.click())
    expect(host.textContent).toContain("Hey!")
    expect(host.textContent?.match(/Maggie Wang/g)).toHaveLength(1)
    expect(host.textContent).toContain("entry_content.transcript.guest")
    expect(host.textContent?.match(/entry_content\.transcript\.speaker/g)).toHaveLength(1)
    await act(async () => host.querySelectorAll("button")[1]?.click())
    expect(seek).toHaveBeenCalledWith("episode", 3.17)
  } finally {
    act(() => root.unmount())
    vi.unstubAllGlobals()
  }
})
