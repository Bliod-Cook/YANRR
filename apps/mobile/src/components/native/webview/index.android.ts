// No `dispatch`: each entry sends to its own WebView, through the bridge `EntryContentWebView` holds
export const SharedWebViewModule = {
  load: () => {
    console.warn("SharedWebViewModule.load is not implemented on Android")
  },
}

export const prepareEntryRenderWebView = () => {}
