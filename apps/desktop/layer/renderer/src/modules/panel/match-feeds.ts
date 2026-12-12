export interface SearchableFeed {
  id: string
  names: (string | null | undefined)[]
  addresses: (string | null | undefined)[]
}

/** The feeds with `keyword` in a name or address, ignoring case; those with a name starting with it come first */
export function matchFeeds(keyword: string, feeds: Iterable<SearchableFeed>): SearchableFeed[] {
  const needle = keyword.toLowerCase()
  const leading: SearchableFeed[] = []
  const other: SearchableFeed[] = []
  for (const feed of feeds) {
    let nameMatch = -1
    for (const name of feed.names) {
      if (!name) continue
      const at = name.toLowerCase().indexOf(needle)
      if (at === -1) continue
      nameMatch = at
      if (at === 0) break
    }
    if (nameMatch === 0) {
      leading.push(feed)
    } else if (nameMatch > 0 || feed.addresses.some((url) => url?.toLowerCase().includes(needle))) {
      other.push(feed)
    }
  }
  return leading.concat(other)
}
