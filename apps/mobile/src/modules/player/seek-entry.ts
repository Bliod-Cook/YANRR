import { getEntry } from "@follow/store/entry/getter"
import { getFeedById } from "@follow/store/feed/getter"
import TrackPlayer from "@rntp/player"

import { player } from "@/src/lib/player"

import { getEntryArtwork } from "./artwork"

/** Chapter links and speaker turns must seek the enclosure belonging to this entry. */
export async function seekEntry(entryId: string, seconds: number) {
  const entry = getEntry(entryId)
  const audio = entry?.attachments?.find((a) => a.mime_type?.startsWith("audio/") && a.url)
  if (!audio?.url) return
  if (TrackPlayer.getActiveMediaItem()?.mediaId !== audio.url) {
    await player.play({
      url: audio.url,
      title: entry?.title,
      artist: entry?.author,
      artwork: getEntryArtwork(
        entry?.media?.find((media) => media.type === "photo")?.url,
        getFeedById(entry?.feedId),
      ),
    })
  }
  await player.seekTo(seconds)
}
