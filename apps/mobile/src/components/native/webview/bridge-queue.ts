export interface PageBridge<Target> {
  dispatch: (type: string, payload?: string) => void
  /** For a WebView that mounted; returns what to call once it is gone */
  attach: (target: Target) => () => void
  /** For a WebView whose page installed its bridge */
  ready: (target: Target) => void
}

/**
 * Messages for the page of an Android WebView, which drops them until the page installed its
 * bridge. Every message sets something, so the latest of each type is kept and sent again each
 * time a page says its bridge is ready, which covers a new or reloaded page.
 *
 * It belongs to what shows one entry rather than to a WebView, so it keeps that entry and its
 * settings while the WebView is gone or made again, and gives them to the next one.
 */
export const createPageBridge = <Target>(
  send: (target: Target, type: string, payload?: string) => void,
): PageBridge<Target> => {
  const latest = new Map<string, string | undefined>()
  let page: { target: Target; isReady: boolean } | null = null

  return {
    dispatch(type, payload) {
      latest.set(type, payload)
      if (page?.isReady) send(page.target, type, payload)
    },
    attach(target) {
      const attached = { target, isReady: false }
      page = attached
      return () => {
        if (page === attached) page = null
      }
    },
    ready(target) {
      if (page?.target !== target) return
      page.isReady = true
      for (const [type, payload] of latest) send(target, type, payload)
    },
  }
}
