import { expect, test } from "vitest"

import { captionCues, currentCaption } from "./caption-cues"

test("pages a long turn without changing the source cue, its time span or speaker", () => {
  const text = `${"一段很长的介绍，".repeat(17)}欢迎回来！`
  const source = { startMs: 210, endMs: 13892, text, speaker: "D" }
  const pages = captionCues([source])
  expect(pages.length).toBeGreaterThan(2)
  expect(pages.map((page) => page.text).join("")).toBe(text)
  expect(pages[0]?.startMs).toBe(210)
  expect(pages.at(-1)?.endMs).toBe(13892)
  for (const [i, page] of pages.entries()) {
    expect(page.speaker).toBe("D")
    expect(page.text.length).toBeLessThanOrEqual(44)
    if (i) expect(page.startMs).toBe(pages[i - 1]?.endMs)
  }
  expect(source.text).toBe(text)
})

test("allows for the speaker column when paging a transcript", () => {
  const cue = {
    startMs: 500,
    endMs: 7500,
    text: "The growth in GPU demand makes hyperscale deployments much more expensive.",
  }
  expect(captionCues([cue])).toEqual([cue])
  const pages = captionCues([{ ...cue, speaker: "A" }])
  expect(pages).toHaveLength(2)
  expect(pages[0]?.text.endsWith(" ")).toBe(true)
  expect(pages.map((page) => page.text).join("")).toBe(cue.text)
})

test("follows the playing cue across silence, seeking and overlapping subtitles", () => {
  const cues = captionCues([
    { startMs: 3000, endMs: 4100, text: "Hey." },
    { startMs: 1500, endMs: 3200, text: "Welcome back!" },
    { startMs: 5200, endMs: 5700, text: "Hi." },
  ])
  expect(currentCaption([], 0)).toBe(-1)
  expect(cues[0]?.text).toBe("Welcome back!")
  expect(currentCaption(cues, 0)).toBe(0)
  expect(currentCaption(cues, 3000)).toBe(1)
  expect(currentCaption(cues, 5000)).toBe(1)
  expect(currentCaption(cues, 5200)).toBe(2)
  expect(currentCaption(cues, 2400)).toBe(0)
})
