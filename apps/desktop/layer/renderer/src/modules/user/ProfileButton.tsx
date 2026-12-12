import { ActionButton } from "@follow/components/ui/button/index.js"
import { RootPortal } from "@follow/components/ui/portal/index.js"
import { EllipsisHorizontalTextWithTooltip } from "@follow/components/ui/typography/EllipsisWithTooltip.js"
import { useMeasure } from "@follow/hooks"
import { transactionQueue } from "@follow/store/sync/transaction-queue"
import { useWhoami } from "@follow/store/user/hooks"
import { cn } from "@follow/utils/utils"
import type { FC } from "react"
import { memo, useCallback, useLayoutEffect, useState } from "react"
import { useTranslation } from "react-i18next"
import { useNavigate } from "react-router"

import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "~/components/ui/dropdown-menu/dropdown-menu"
import { useDialog } from "~/components/ui/modal/stacked/hooks"
import { useFeature } from "~/hooks/biz/useFeature"
import { settingSyncQueue } from "~/modules/settings/helper/sync-queue"
import { useSettingModal } from "~/modules/settings/modal/use-setting-modal-hack"
import { signOut, useSession } from "~/queries/auth"

import { LoginButton } from "./LoginButton"
import { UserAvatar } from "./UserAvatar"

export type ProfileButtonProps = {
  animatedAvatar?: boolean
}

export const ProfileButton: FC<ProfileButtonProps> = memo((props) => {
  const { status, session } = useSession()
  const whoami = useWhoami()
  const user = session?.user ?? whoami
  const settingModalPresent = useSettingModal()
  const { t } = useTranslation()
  const { ask } = useDialog()
  const aiEnabled = useFeature("ai")
  const [dropdown, setDropdown] = useState(false)

  const navigate = useNavigate()

  if (status !== "authenticated" && !user) {
    return (
      <>
        <ActionButton
          data-testid="guest-settings-button"
          tooltip={t("user_button.preferences")}
          shortcut="$mod+,"
          onClick={() => {
            settingModalPresent()
          }}
        >
          <i className="i-mgc-settings-7-cute-re size-5 text-text-secondary" />
        </ActionButton>
        <LoginButton />
      </>
    )
  }

  return (
    <DropdownMenu onOpenChange={setDropdown}>
      <DropdownMenuTrigger
        asChild
        className="!outline-none focus-visible:bg-theme-item-hover data-[state=open]:bg-transparent"
        data-testid="profile-menu-trigger"
      >
        {props.animatedAvatar ? (
          <TransitionAvatar data-testid="profile-menu-trigger" stage={dropdown ? "zoom-in" : ""} />
        ) : (
          <UserAvatar
            data-testid="profile-menu-trigger"
            hideName
            className="size-6 p-0 [&_*]:border-0"
          />
        )}
      </DropdownMenuTrigger>

      <DropdownMenuContent
        className="min-w-[240px] overflow-visible px-1 pt-6 macos:bg-material-opaque"
        side="bottom"
        align="center"
      >
        <DropdownMenuLabel>
          <div className="text-center leading-none">
            <EllipsisHorizontalTextWithTooltip className="mx-auto max-w-[20ch] truncate text-lg">
              {user?.name}
            </EllipsisHorizontalTextWithTooltip>
          </div>
        </DropdownMenuLabel>

        <DropdownMenuSeparator />

        {aiEnabled && (
          <DropdownMenuItem
            className="pl-3"
            onClick={() => {
              navigate("/ai")
            }}
            icon={<i className="i-mgc-ai-cute-re" />}
          >
            {t("user_button.ai")}
          </DropdownMenuItem>
        )}

        <DropdownMenuItem
          className="pl-3"
          data-testid="profile-menu-preferences"
          onClick={() => {
            settingModalPresent()
          }}
          icon={<i className="i-mgc-settings-7-cute-re" />}
          shortcut={"$mod+,"}
        >
          {t("user_button.preferences")}
        </DropdownMenuItem>

        <DropdownMenuSeparator />

        <DropdownMenuItem
          className="pl-3"
          onClick={() => {
            navigate("/action")
          }}
          icon={<i className="i-mgc-magic-2-cute-re" />}
        >
          {t("words.actions")}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          className="pl-3"
          data-testid="profile-menu-logout"
          onClick={() => {
            const count = transactionQueue.getPendingCount() + settingSyncQueue.getPendingCount()
            if (!count) return signOut()
            ask({
              title: t("user_button.log_out"),
              message: t("general.rebuild_database.warning.pending", { ns: "settings", count }),
              variant: "danger",
              confirmText: t("user_button.log_out"),
              onConfirm: signOut,
            })
          }}
          icon={<i className="i-mgc-exit-cute-re" />}
        >
          {t("user_button.log_out")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
})
ProfileButton.displayName = "ProfileButton"

const TransitionAvatar = ({
  ref: forwardRef,
  stage,
  ...props
}: {
  stage: "zoom-in" | ""
} & React.HTMLAttributes<HTMLButtonElement> & {
    ref?: React.Ref<HTMLButtonElement | null>
  }) => {
  const [ref, { x, y }, forceRefresh] = useMeasure()
  const [avatarHovered, setAvatarHovered] = useState(false)

  const zoomIn = stage === "zoom-in"
  const [currentZoomIn, setCurrentZoomIn] = useState(false)
  useLayoutEffect(() => {
    if (zoomIn) {
      setCurrentZoomIn(true)
    }
  }, [zoomIn])

  return (
    <>
      <ActionButton
        {...props}
        ref={forwardRef}
        onMouseEnter={useCallback(() => {
          forceRefresh()
          setAvatarHovered(true)
        }, [forceRefresh])}
        onMouseLeave={useCallback(() => {
          setAvatarHovered(false)
        }, [])}
      >
        <UserAvatar ref={ref} className="h-6 p-0 [&_*]:border-0" hideName />
      </ActionButton>
      {x !== 0 && y !== 0 && (avatarHovered || zoomIn || currentZoomIn) && (
        <RootPortal>
          <UserAvatar
            style={{
              left: x - (zoomIn ? 16 : 0),
              top: y,
            }}
            className={cn(
              "pointer-events-none fixed -bottom-6 p-0 duration-200 [&_*]:border-0",
              "transform-gpu will-change-[left,top,height]",
              zoomIn ? "z-[99] h-14" : "z-[-1] h-6",
            )}
            hideName
            onTransitionEnd={() => {
              if (!zoomIn && currentZoomIn) {
                setCurrentZoomIn(false)
              }
            }}
          />
        </RootPortal>
      )}
    </>
  )
}
