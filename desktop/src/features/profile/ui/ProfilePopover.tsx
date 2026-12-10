import * as React from "react";

import { Popover, PopoverContent, PopoverTrigger } from "@/shared/ui/popover";
import { ProfileAvatar } from "@/features/profile/ui/ProfileAvatar";
import { useUpdateProfileMutation } from "@/features/profile/hooks";
import { ProfileAvatarDialog } from "@/features/settings/ui/ProfileAvatarDialog";
import { SettingsIcon } from "@/shared/ui/colonyIcons";
import { isMacPlatform } from "@/shared/lib/platform";
import { CameraIcon, FeedbackIcon } from "./profileIcons";
import "./ProfileMenus.css";

interface ProfilePopoverProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Additional account actions rendered in the existing account menu. */
  additionalMenuItems?: React.ReactNode;
  align?: "start" | "center" | "end";
  placement?: "top" | "bottom";
  largeTouchTargets?: boolean;
  displayName: string;
  /** The person's own job title, shown under their name. */
  jobTitle?: string | null;
  avatarUrl: string | null;
  pubkey?: string | null;
  avatarDataUrl?: string | null;
  onOpenSettings: (section?: "profile" | "appearance") => void;
  onSendFeedback?: () => void;
  children: React.ReactNode;
  // Optional outer container whose clicks should NOT close the popover.
  // Used when auxiliary triggers (avatar, status text) live alongside the
  // primary PopoverTrigger and toggle the popover via controlled `open`.
  triggerContainerRef?: React.RefObject<HTMLElement | null>;
  /** Colour mode of the app, for the light/dark switch row. */
  isDark?: boolean;
  /** Switches between the light and dark twin of the current theme. */
  onToggleTheme?: () => void;
}

/**
 * The account menu, opened from the sidebar footer (`ProfilePopover.dc.html`):
 * who you are, your photo, feedback and Settings.
 */
export function ProfilePopover({
  open,
  onOpenChange,
  additionalMenuItems,
  align = "start",
  placement = "top",
  largeTouchTargets = false,
  displayName,
  jobTitle,
  avatarUrl,
  pubkey,
  avatarDataUrl,
  onOpenSettings,
  onSendFeedback,
  children,
  triggerContainerRef,
  isDark = false,
  onToggleTheme,
}: ProfilePopoverProps) {
  const [avatarDialogOpen, setAvatarDialogOpen] = React.useState(false);
  const updateProfile = useUpdateProfileMutation();
  const settingsShortcutLabel = isMacPlatform() ? "\u2318," : "Ctrl+,";

  function closePopover() {
    onOpenChange(false);
  }

  return (
    <>
      <Popover open={open} onOpenChange={onOpenChange}>
        <PopoverTrigger asChild>{children}</PopoverTrigger>

        <PopoverContent
          align={align}
          alignOffset={align === "start" ? -52 : 0}
          className="pm-menu"
          data-large-touch-targets={largeTouchTargets ? "true" : undefined}
          data-testid="profile-popover"
          onInteractOutside={(event) => {
            const target = event.target as Node | null;
            if (target && triggerContainerRef?.current?.contains(target)) {
              // Click on an auxiliary trigger inside the same card
              // (e.g. avatar or status) - let that trigger toggle the
              // controlled state instead of auto-closing here.
              event.preventDefault();
            }
          }}
          side={placement}
          sideOffset={placement === "top" ? 27 : 8}
        >
          <div aria-label="Profile menu" className="pm-list" role="menu">
            {/* Identity: photo and name. */}
            <div className="pm-identity">
              <span className="pm-avatar">
                <ProfileAvatar
                  avatarDataUrl={avatarDataUrl}
                  avatarUrl={avatarUrl}
                  pubkey={pubkey}
                  className="pm-avatar-image"
                  label={displayName}
                />
              </span>
              <span className="pm-identity-copy">
                <span className="pm-name">{displayName}</span>
                {jobTitle ? (
                  <span
                    className="pm-job-title"
                    data-testid="profile-popover-job-title"
                  >
                    {jobTitle}
                  </span>
                ) : null}
              </span>
            </div>

            <button
              className="pm-row"
              data-testid="profile-popover-change-photo"
              onClick={() => {
                closePopover();
                window.requestAnimationFrame(() => {
                  setAvatarDialogOpen(true);
                });
              }}
              role="menuitem"
              type="button"
            >
              <CameraIcon size={18} />
              <span className="pm-row-label">Change photo</span>
            </button>

            <hr className="pm-rule" />

            {onSendFeedback ? (
              <button
                className="pm-row"
                data-testid="profile-popover-send-feedback"
                onClick={() => {
                  closePopover();
                  window.requestAnimationFrame(() => {
                    onSendFeedback();
                  });
                }}
                role="menuitem"
                type="button"
              >
                <FeedbackIcon size={18} />
                <span className="pm-row-label">Send feedback</span>
              </button>
            ) : null}

            {onToggleTheme ? (
              <button
                aria-label={
                  isDark ? "Switch to light theme" : "Switch to dark theme"
                }
                className="pm-row"
                data-testid="sidebar-theme-toggle"
                onClick={() => {
                  closePopover();
                  onToggleTheme();
                }}
                role="menuitem"
                type="button"
              >
                <span className="pm-row-icon-gap" />
                <span className="pm-row-label">
                  {isDark ? "Switch to light theme" : "Switch to dark theme"}
                </span>
              </button>
            ) : null}

            {additionalMenuItems}

            <button
              className="pm-row"
              data-testid="profile-popover-settings"
              onClick={() => {
                closePopover();
                window.requestAnimationFrame(() => {
                  onOpenSettings();
                });
              }}
              role="menuitem"
              type="button"
            >
              <SettingsIcon size={18} />
              <span className="pm-row-label">Settings</span>
              <kbd className="pm-kbd">{settingsShortcutLabel}</kbd>
            </button>
          </div>
        </PopoverContent>
      </Popover>

      <ProfileAvatarDialog
        avatarUrl={avatarUrl ?? ""}
        displayName={displayName}
        onOpenChange={setAvatarDialogOpen}
        onSave={async (nextAvatarUrl) => {
          await updateProfile.mutateAsync({ avatarUrl: nextAvatarUrl });
        }}
        open={avatarDialogOpen}
      />
    </>
  );
}
