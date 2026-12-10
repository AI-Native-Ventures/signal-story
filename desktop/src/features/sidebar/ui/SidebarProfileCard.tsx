import * as React from "react";

import { useSelfProfileCache } from "@/features/profile/hooks";
import { ProfileAvatar } from "@/features/profile/ui/ProfileAvatar";
import { ProfilePopover } from "@/features/profile/ui/ProfilePopover";
import type { SettingsSection } from "@/features/settings/ui/SettingsPanels";
import type { Profile } from "@/shared/api/types";
import { useTheme } from "@/shared/theme/ThemeProvider";
import {
  getThemePair,
  type SyntaxThemeName,
} from "@/shared/theme/theme-loader";

type SidebarProfileCardProps = {
  onOpenSettings: (section?: SettingsSection) => void;
  onSendFeedback?: () => void;
  profile?: Profile;
  resolvedDisplayName: string;
};

export function SidebarProfileCard({
  onOpenSettings,
  onSendFeedback,
  profile,
  resolvedDisplayName,
}: SidebarProfileCardProps) {
  const selfProfileCache = useSelfProfileCache();
  const {
    accentColor,
    applyAppearance,
    fieldColors,
    isDark,
    selectedThemeName,
  } = useTheme();
  const [profilePopoverOpen, setProfilePopoverOpen] = React.useState(false);
  const profileCardRef = React.useRef<HTMLDivElement | null>(null);
  const toggleProfilePopover = React.useCallback(
    () => setProfilePopoverOpen((prev) => !prev),
    [],
  );
  const handleCardClick = React.useCallback(
    (event: React.MouseEvent<HTMLDivElement>) => {
      const target = event.target;
      if (
        !(target instanceof Node) ||
        !profileCardRef.current?.contains(target)
      ) {
        return;
      }
      toggleProfilePopover();
    },
    [toggleProfilePopover],
  );

  const toggleTheme = React.useCallback(() => {
    const pairedTheme = getThemePair(selectedThemeName as SyntaxThemeName);
    applyAppearance({
      accent: accentColor,
      field: fieldColors,
      followSystem: false,
      theme: pairedTheme ?? (isDark ? "buzz" : "buzz-dark"),
    });
  }, [accentColor, applyAppearance, fieldColors, isDark, selectedThemeName]);

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions lint/a11y/useKeyWithClickEvents: child buttons provide keyboard access; wrapper fills pointer gaps between them.
    <div
      className="group/profile-card cursor-pointer rounded-xl px-2 py-2 transition-colors hover:bg-sidebar-border/35"
      data-testid="sidebar-profile-card"
      onClick={handleCardClick}
      ref={profileCardRef}
    >
      <div className="colony-sidebar-profile-row flex min-w-0 items-center gap-2">
        <button
          aria-label={`Open profile menu for ${resolvedDisplayName}`}
          className="relative shrink-0 rounded-xl outline-hidden focus:outline-none focus-visible:outline-none"
          data-testid="sidebar-profile-avatar-button"
          onClick={(event) => {
            event.stopPropagation();
            toggleProfilePopover();
          }}
          type="button"
        >
          <span className="colony-sidebar-profile-avatar">
            <ProfileAvatar
              avatarDataUrl={selfProfileCache?.avatarDataUrl ?? null}
              avatarUrl={profile?.avatarUrl ?? null}
              pubkey={profile?.pubkey}
              className="size-full text-sm"
              iconClassName="h-4 w-4"
              label={resolvedDisplayName}
              testId="sidebar-profile-avatar"
            />
          </span>
        </button>

        <div className="min-w-0 flex-1">
          <ProfilePopover
            open={profilePopoverOpen}
            onOpenChange={setProfilePopoverOpen}
            avatarDataUrl={selfProfileCache?.avatarDataUrl ?? null}
            avatarUrl={profile?.avatarUrl ?? null}
            pubkey={profile?.pubkey}
            displayName={resolvedDisplayName}
            jobTitle={profile?.jobTitle ?? null}
            onOpenSettings={onOpenSettings}
            onSendFeedback={onSendFeedback}
            isDark={isDark}
            onToggleTheme={toggleTheme}
            triggerContainerRef={profileCardRef}
          >
            <button
              onClick={(event) => {
                event.stopPropagation();
                toggleProfilePopover();
              }}
              className="block w-full min-w-0 rounded-sm text-left text-sidebar-foreground outline-hidden focus:outline-none focus-visible:outline-none"
              data-testid="open-settings"
              type="button"
            >
              <p
                className="truncate text-sm font-semibold leading-tight text-current"
                data-testid="sidebar-profile-name"
              >
                {resolvedDisplayName}
              </p>
            </button>
          </ProfilePopover>
        </div>
      </div>
    </div>
  );
}
