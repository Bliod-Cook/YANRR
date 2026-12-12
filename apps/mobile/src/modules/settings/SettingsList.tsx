import { transactionQueue } from "@follow/store/sync/transaction-queue"
import { useWhoami } from "@follow/store/user/hooks"
import i18next from "i18next"
import type { FC } from "react"
import { Fragment, useMemo } from "react"
import { useTranslation } from "react-i18next"
import { PixelRatio, View } from "react-native"

import {
  GroupedInsetListCard,
  GroupedInsetListNavigationLink,
  GroupedInsetListNavigationLinkIcon,
} from "@/src/components/ui/grouped/GroupedList"
import { Text } from "@/src/components/ui/typography/Text"
import { DatabaseIcon } from "@/src/icons/database"
import { ExitCuteFiIcon } from "@/src/icons/exit_cute_fi"
import { FlashlightCuteReIcon } from "@/src/icons/flashlight_cute_re"
import { Magic2CuteFiIcon } from "@/src/icons/magic_2_cute_fi"
import { PaletteCuteFiIcon } from "@/src/icons/palette_cute_fi"
import { Settings1CuteFiIcon } from "@/src/icons/settings_1_cute_fi"
import { StarCuteFiIcon } from "@/src/icons/star_cute_fi"
import { UserSettingCuteFiIcon } from "@/src/icons/user_setting_cute_fi"
import { signOut } from "@/src/lib/auth"
import { Dialog } from "@/src/lib/dialog"
import { useNavigation } from "@/src/lib/navigation/hooks"
import type { Navigation } from "@/src/lib/navigation/Navigation"
import { settingSyncQueue } from "@/src/modules/settings/sync-queue"

import { AboutScreen } from "./routes/About"
import { AccountScreen } from "./routes/Account"
import { ActionsScreen } from "./routes/Actions"
import { AppearanceScreen } from "./routes/Appearance"
import { DataScreen } from "./routes/Data"
import { GeneralScreen } from "./routes/General"
import { SpotlightScreen } from "./routes/Spotlight"

type SettingsNavigationTranslationKey =
  | "titles.general"
  | "titles.appearance"
  | "titles.spotlight"
  | "titles.data_control"
  | "titles.account"
  | "titles.actions"
  | "titles.about"
  | "titles.sign_out"

interface GroupNavigationLinkBase {
  icon: React.ElementType
  onPress: (data: { navigation: Navigation }) => void
  iconBackgroundColor: string
  anonymous?: boolean
  testID?: string
}

type GroupNavigationLink = GroupNavigationLinkBase & {
  translationKey: SettingsNavigationTranslationKey
}

const SettingGroupNavigationLinks: GroupNavigationLink[] = [
  {
    translationKey: "titles.general",
    icon: Settings1CuteFiIcon,
    onPress: ({ navigation }) => {
      navigation.pushControllerView(GeneralScreen)
    },
    iconBackgroundColor: "#F43F5E",
    testID: "settings-general-link",
  },
  {
    translationKey: "titles.appearance",
    icon: PaletteCuteFiIcon,
    onPress: ({ navigation }) => {
      navigation.pushControllerView(AppearanceScreen)
    },
    iconBackgroundColor: "#8B5CF6",
  },
  {
    translationKey: "titles.spotlight",
    icon: FlashlightCuteReIcon,
    onPress: ({ navigation }) => {
      navigation.pushControllerView(SpotlightScreen)
    },
    iconBackgroundColor: "#14B8A6",
  },
  {
    translationKey: "titles.data_control",
    icon: DatabaseIcon,
    onPress: ({ navigation }) => {
      navigation.pushControllerView(DataScreen)
    },
    iconBackgroundColor: "#3B82F6",
    anonymous: false,
  },
  {
    translationKey: "titles.account",
    icon: UserSettingCuteFiIcon,
    onPress: ({ navigation }) => {
      navigation.pushControllerView(AccountScreen)
    },
    iconBackgroundColor: "#F97316",
    anonymous: false,
    testID: "settings-account-link",
  },
]

const DataGroupNavigationLinks: GroupNavigationLink[] = [
  {
    translationKey: "titles.actions",
    icon: Magic2CuteFiIcon,
    onPress: ({ navigation }) => {
      navigation.pushControllerView(ActionsScreen)
    },
    iconBackgroundColor: "#9333EA",
    anonymous: false,
  },
]

const AboutGroupNavigationLinks: GroupNavigationLink[] = [
  {
    translationKey: "titles.about",
    icon: StarCuteFiIcon,
    onPress: ({ navigation }) => {
      navigation.pushControllerView(AboutScreen)
    },
    iconBackgroundColor: "#EAB308",
  },
]

const ActionGroupNavigationLinks: GroupNavigationLink[] = [
  {
    translationKey: "titles.sign_out",
    icon: ExitCuteFiIcon,
    onPress: () => {
      const count = transactionQueue.getPendingCount() + settingSyncQueue.getPendingCount()
      Dialog.show({
        id: "settings-sign-out-dialog",
        title: i18next.t("profile.sign_out.confirm_title", { ns: "settings" }),
        content: (
          <View>
            <Text className="text-label">
              {i18next.t("profile.sign_out.confirm_message", { ns: "settings" })}
              {count > 0 &&
                `\n${i18next.t("general.rebuild_database.warning.pending", { ns: "settings", count })}`}
            </Text>
          </View>
        ),
        variant: "destructive",
        confirmText: i18next.t("titles.sign_out", { ns: "settings" }),
        cancelText: i18next.t("words.cancel", { ns: "common" }),
        onConfirm: async () => {
          await signOut()
        },
      })
    },
    iconBackgroundColor: "#DC2626",
    anonymous: false,
    testID: "settings-sign-out",
  },
]

const NavigationLinkGroup: FC<{
  links: GroupNavigationLink[]
}> = ({ links }) => {
  const navigation = useNavigation()
  const { t } = useTranslation("settings")

  return (
    <GroupedInsetListCard>
      {links.map((link) => (
        <GroupedInsetListNavigationLink
          key={link.translationKey}
          label={String(t(link.translationKey))}
          icon={
            <GroupedInsetListNavigationLinkIcon backgroundColor={link.iconBackgroundColor}>
              <link.icon height={18} width={18} color="#fff" />
            </GroupedInsetListNavigationLinkIcon>
          }
          testID={link.testID}
          onPress={() => link.onPress({ navigation })}
        />
      ))}
    </GroupedInsetListCard>
  )
}

const navigationGroups = [
  SettingGroupNavigationLinks,
  DataGroupNavigationLinks,
  AboutGroupNavigationLinks,
  ActionGroupNavigationLinks,
] as const

export const SettingsList: FC = () => {
  const whoami = useWhoami()

  const filteredNavigationGroups = useMemo(() => {
    return navigationGroups
      .map((group) => {
        const filteredGroup = group.filter((link) => link.anonymous !== !!whoami)

        if (filteredGroup.length === 0) return false
        return filteredGroup
      })
      .filter((group): group is GroupNavigationLink[] => group !== false)
  }, [whoami])

  const pixelRatio = PixelRatio.get()
  const groupGap = 100 / pixelRatio
  const marginTop = 44 / pixelRatio

  return (
    <View className="flex-1 bg-system-grouped-background pb-4" style={{ marginTop }}>
      {filteredNavigationGroups.map((group, index) => {
        return (
          <Fragment key={group[0]!.translationKey}>
            <NavigationLinkGroup links={group} />
            {index < filteredNavigationGroups.length - 1 && <View style={{ height: groupGap }} />}
          </Fragment>
        )
      })}
    </View>
  )
}
