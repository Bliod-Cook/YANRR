import { getStorageNS } from "@follow/utils/ns"
import { expect, test, vi } from "vitest"

test("resumes a saved muted episode with the audio element muted", async () => {
  const key = getStorageNS("player")
  localStorage.setItem(
    key,
    JSON.stringify({ src: "https://example.com/episode.mp3", isMute: true }),
  )
  const { AudioPlayer } = await import("./player")
  vi.spyOn(AudioPlayer.audio, "play").mockResolvedValue(undefined)
  try {
    await AudioPlayer.mount(AudioPlayer.get())
    expect(AudioPlayer.audio.muted).toBe(true)
  } finally {
    AudioPlayer.close()
    vi.restoreAllMocks()
    localStorage.removeItem(key)
  }
})

test("a late failure from the first source cannot pause a second source", async () => {
  const { AudioPlayer } = await import("./player")
  let reject!: (e: Error) => void
  const first = new Promise<void>((_, r) => (reject = r))
  vi.spyOn(AudioPlayer.audio, "play").mockReturnValueOnce(first).mockResolvedValue(undefined)
  try {
    const pending = AudioPlayer.mount({
      entryId: "entry1",
      src: "https://example.org/a.mp3",
      currentTime: 0,
    })
    await AudioPlayer.mount({ entryId: "entry2", src: "https://example.org/b.mp3", currentTime: 0 })
    expect(AudioPlayer.get().status).toBe("playing")
    reject(new DOMException("first load failure", "NotSupportedError"))
    await pending

    expect(AudioPlayer.get().status).toBe("playing")
  } finally {
    AudioPlayer.close()
    vi.restoreAllMocks()
  }
})

test("timestamps for two episodes sharing a URL jump to the right one", async () => {
  const { AudioPlayer } = await import("./player")
  vi.spyOn(AudioPlayer.audio, "play").mockResolvedValue(undefined)
  const src = "https://example.org/episode.mp3"
  try {
    await AudioPlayer.mount({ entryId: "entry1", src, currentTime: 0 })
    await AudioPlayer.mount({ entryId: "entry2", src, currentTime: 25 })

    expect(AudioPlayer.audio.currentTime).toBe(25)
  } finally {
    AudioPlayer.close()
    vi.restoreAllMocks()
  }
})
