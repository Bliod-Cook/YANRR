import { useMobile } from "@follow/components/hooks/useMobile.js"
import { useIsDark } from "@follow/hooks"
import { IN_ELECTRON } from "@follow/shared/constants"
import { getAccentColorValue } from "@follow/shared/settings/constants"
import type { UISettings } from "@follow/shared/settings/interface"
import { syncEngine } from "@follow/store/sync/sync-engine"
import { useUnreadAll } from "@follow/store/unread/hooks"
import { hexToHslString } from "@follow/utils"
import { getOS } from "@follow/utils/utils"
import i18next from "i18next"
import { useEffect, useInsertionEffect, useLayoutEffect } from "react"

import { useGeneralSettingKey } from "~/atoms/settings/general"
import { useUISettingValue } from "~/atoms/settings/ui"
import { useSubscriptionColumnShow } from "~/atoms/sidebar"
import { I18N_LOCALE_KEY } from "~/constants"
import { useReduceMotion } from "~/hooks/biz/useReduceMotion"
import { useSyncTheme } from "~/hooks/common"
import { langChain } from "~/i18n"
import { ipcServices } from "~/lib/client"
import { buildAppFontFamily } from "~/lib/font-family"
import { loadLanguageAndApply } from "~/lib/load-language"

/** The dock badge shows the unread count the app knows, and nothing else writes it */
export const useUpdateDockBadge = (setting: UISettings) => {
  const unreadCount = useUnreadAll()

  useEffect(() => {
    ipcServices?.dock.setDockBadge(setting.showDockBadge ? unreadCount : 0)
  }, [unreadCount, setting.showDockBadge])

  // Closing or minimizing the window on macOS only hides the page, while the badge stays in
  // the Dock: the counts behind it keep coming in from the sync engine.
  useEffect(() => {
    if (!IN_ELECTRON || getOS() !== "macOS" || !setting.showDockBadge) return
    syncEngine.setPullsWhileHidden(true)
    return () => syncEngine.setPullsWhileHidden(false)
  }, [setting.showDockBadge])
}
const useUISettingSync = () => {
  const setting = useUISettingValue()
  const mobile = useMobile()
  useSyncTheme()
  useInsertionEffect(() => {
    const root = document.documentElement
    root.style.fontSize = `${setting.uiTextSize * (mobile ? 0.875 : 1)}px`
  }, [setting.uiTextSize, mobile])

  const isDark = useIsDark()
  useInsertionEffect(() => {
    const root = document.documentElement
    // 21.6 100% 50%;
    root.style.setProperty(
      "--fo-a",
      hexToHslString(getAccentColorValue(setting.accentColor)[isDark ? "dark" : "light"]),
    )
  }, [setting.accentColor, isDark])

  useInsertionEffect(() => {
    const root = document.documentElement
    const fontCss = buildAppFontFamily(setting.uiFontFamily)

    Object.assign(root.style, {
      fontFamily: fontCss,
    })
    root.style.cssText += `\n--fo-font-family: ${fontCss}`
    root.style.cssText += `\n--pointer: ${setting.usePointerCursor ? "pointer" : "default"}`
    Object.assign(document.body.style, {
      fontFamily: fontCss,
    })
  }, [setting.uiFontFamily, setting.usePointerCursor])

  useUpdateDockBadge(setting)
}

const useDataAttrSync = () => {
  const columnShow = useSubscriptionColumnShow()
  useEffect(() => {
    document.documentElement.dataset.leftColumnHidden = (!columnShow).toString()
  }, [columnShow])
}

const useUXSettingSync = () => {
  const reduceMotion = useReduceMotion()
  useLayoutEffect(() => {
    document.documentElement.dataset.motionReduce = reduceMotion ? "true" : "false"
  }, [reduceMotion])
}

const useLanguageSync = () => {
  const language = useGeneralSettingKey("language")
  useEffect(() => {
    let mounted = true

    if (language === "zh-TW") {
      loadLanguageAndApply("zh-CN")
    }
    loadLanguageAndApply(language as string).then(() => {
      langChain.next(() => {
        if (mounted) {
          localStorage.setItem(I18N_LOCALE_KEY, language as string)
          return i18next.changeLanguage(language as string)
        }
      })
    })

    return () => {
      mounted = false
    }
  }, [language])
}
export const SettingSync = () => {
  useUISettingSync()
  useUXSettingSync()
  useLanguageSync()
  useDataAttrSync()
  return null
}
