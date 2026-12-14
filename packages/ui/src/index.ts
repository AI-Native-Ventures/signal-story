export { Button } from "./buttons/Button.tsx";
export type { ButtonProps, ButtonSize, ButtonVariant } from "./buttons/Button.tsx";
export { CardLink } from "./buttons/CardLink.tsx";
export type { CardLinkProps } from "./buttons/CardLink.tsx";
export { IconButton } from "./buttons/IconButton.tsx";
export type { IconButtonProps, IconButtonSize } from "./buttons/IconButton.tsx";
export { RowLink } from "./buttons/RowLink.tsx";
export type { RowLinkProps } from "./buttons/RowLink.tsx";
export { isPlainLeftClick, linkProps, navigateClick } from "./buttons/link.ts";
export { Spinner } from "./buttons/Spinner.tsx";
export type { SpinnerProps } from "./buttons/Spinner.tsx";
export { TextLink } from "./buttons/TextLink.tsx";
export type { TextLinkProps } from "./buttons/TextLink.tsx";
export { Icon } from "./icons/Icon.tsx";
export type { IconName, IconProps } from "./icons/Icon.tsx";
export { ChatInput, type ChatInputProps } from "./fields/ChatInput.tsx";
export { CodeDigit, type CodeDigitProps, type CodeDigitStatus } from "./fields/CodeDigit.tsx";
export { FieldMessage, type FieldSurface, type PreviewState } from "./fields/FieldShell.tsx";
export { NumberField, type NumberFieldProps } from "./fields/NumberField.tsx";
export { OtpField, type OtpFieldProps } from "./fields/OtpField.tsx";
export { PhoneField, type PhoneFieldProps } from "./fields/PhoneField.tsx";
export { SearchField, type SearchFieldProps } from "./fields/SearchField.tsx";
export { TextArea, type TextAreaProps } from "./fields/TextArea.tsx";
export { TextField, type TextFieldProps } from "./fields/TextField.tsx";
// Choice controls (Task 12)
export { AgentChip, type AgentChipProps } from "./choices/AgentChip.tsx";
export { Checkbox, type CheckboxProps } from "./choices/Checkbox.tsx";
export { ChoiceCard, ChoiceCardText, type ChoiceCardProps, type ChoiceCardTextProps } from "./choices/ChoiceCard.tsx";
export { ChoiceError, type ChoiceErrorProps } from "./choices/ChoiceError.tsx";
export { ChoicePill, type ChoicePillProps } from "./choices/ChoicePill.tsx";
export { DayTile, type DayTileProps } from "./choices/DayTile.tsx";
export { DropdownTrigger, type DropdownTriggerProps } from "./choices/DropdownTrigger.tsx";
export { FilterChip, type FilterChipProps } from "./choices/FilterChip.tsx";
export type { Labelling } from "./choices/labelling.tsx";
export { Radio, RadioMark, type RadioMarkProps, type RadioProps } from "./choices/Radio.tsx";
export { Segmented, type SegmentedOptionSpec, type SegmentedProps } from "./choices/Segmented.tsx";
export { Switch, type SwitchProps } from "./choices/Switch.tsx";
export { AgentPortrait, type AgentName, type AgentPortraitProps, type AgentPortraitSize } from "./status/AgentPortrait.tsx";
export { Avatar, type AvatarProps, type AvatarSize, type AvatarTone } from "./status/Avatar.tsx";
export { Badge, type BadgeProps, type BadgeTone } from "./status/Badge.tsx";
export { CheckBadge, type CheckBadgeProps, type CheckBadgeSize } from "./status/CheckBadge.tsx";
export { Count, type CountProps, type CountTone } from "./status/Count.tsx";
export { DatePill, type DatePillProps } from "./status/DatePill.tsx";
export { Dot, type DotProps, type DotTone } from "./status/Dot.tsx";
export { IconTile, type IconTileProps, type IconTileSize, type IconTileTone } from "./status/IconTile.tsx";
export { ProgressBar, type ProgressBarProps, type ProgressTone } from "./status/ProgressBar.tsx";
export {
  StatusBadge,
  type ComputerStatus,
  type ConnectionStatus,
  type StatusBadgeProps,
  type StatusBadgeStatus,
} from "./status/StatusBadge.tsx";
export { StepMarker, type StepMarkerProps, type StepMarkerState, type StepMarkerSurface } from "./status/StepMarker.tsx";
// Surfaces (Task 14)
export { Card, type CardProps, type CardVariant } from "./surfaces/Card.tsx";
export { EmptyState, type EmptyStateProps } from "./surfaces/EmptyState.tsx";
export { Lane, QueueCard, type LaneDot, type LaneProps, type QueueCardProps } from "./surfaces/Lane.tsx";
export { Modal, ModalSurface, type ModalProps, type ModalSurfaceProps } from "./surfaces/Modal.tsx";
export { Notice, type NoticeProps, type NoticeTone } from "./surfaces/Notice.tsx";
export { Panel, type PanelGap, type PanelProps } from "./surfaces/Panel.tsx";
export { StatTile, type StatTileProps, type StatTileTone } from "./surfaces/StatTile.tsx";
// Lists and text (Task 15)
export { ChatBubble, type ChatBubbleProps } from "./lists/ChatBubble.tsx";
export { CardHead, type CardHeadProps } from "./lists/CardHead.tsx";
export { CheckList, type CheckItem, type CheckListProps } from "./lists/CheckList.tsx";
export { Eyebrow, type EyebrowProps } from "./lists/Eyebrow.tsx";
export { FactRows, type Fact, type FactRowsProps } from "./lists/FactRows.tsx";
export { HairlineRow, type HairlineRowProps } from "./lists/HairlineRow.tsx";
export { Heatmap, type HeatCell, type HeatLevel, type HeatmapProps, type HeatmapRow } from "./lists/Heatmap.tsx";
export { ListRow, type ListRowProps } from "./lists/ListRow.tsx";
export { PageTitle, type PageTitleProps } from "./lists/PageTitle.tsx";
export { SectionTitle, type SectionTitleProps } from "./lists/SectionTitle.tsx";
export { Table, type TableColumn, type TableProps, type TableRow } from "./lists/Table.tsx";
export { TickList, type TickListProps } from "./lists/TickList.tsx";
export { VisuallyHidden, type VisuallyHiddenProps } from "./lists/VisuallyHidden.tsx";
// Shells (Task 16)
export {
  AdminNav,
  AdminNavRoutingProvider,
  type AdminNavId,
  type AdminNavProps,
  type AdminNavRouting,
} from "./shells/AdminNav.tsx";
export { AdminScrimShell, type AdminScrimShellProps } from "./shells/AdminScrimShell.tsx";
export { AdminShell, type AdminShellProps } from "./shells/AdminShell.tsx";
export { Brand, type BrandProps } from "./shells/Brand.tsx";
export { NavItem, type NavItemProps } from "./shells/NavItem.tsx";
export { PhoneShell, type PhoneBodyGap, type PhoneShellProps } from "./shells/PhoneShell.tsx";
export { PillNav, type PillLink, type PillNavProps } from "./shells/PillNav.tsx";
export { TopBarActions, type TopBarActionsProps } from "./shells/TopBarActions.tsx";
export { PhoneTopBar, type PhoneTopBarProps } from "./shells/PhoneTopBar.tsx";
export { StickyFooter, type StickyFooterProps } from "./shells/StickyFooter.tsx";
export { SubNav, SubNavItem, type SubNavItemProps, type SubNavLink, type SubNavProps } from "./shells/SubNav.tsx";
export { TabBar, TabBarItem, type TabBarItemProps, type TabBarLink, type TabBarProps } from "./shells/TabBar.tsx";
export { Tab, UnderlineTabs, type TabLink, type TabProps, type UnderlineTabsProps } from "./shells/UnderlineTabs.tsx";
// Frames and overlays (C3)
export { useModalLayer } from "./surfaces/Modal.tsx";
export { AgentTarget } from "./frames/AgentTarget.tsx";
export { BrowserBanner, type BrowserBannerProps } from "./frames/BrowserBanner.tsx";
export {
  BrowserFrame,
  BrowserPage,
  BrowserStrip,
  type BrowserFrameProps,
  type BrowserStripProps,
} from "./frames/BrowserFrame.tsx";
export { ChartTable, type ChartRow, type ChartTableProps } from "./frames/ChartTable.tsx";
export {
  CoachMark,
  CoachMarkCard,
  type CoachMarkCardProps,
  type CoachMarkProps,
} from "./frames/CoachMark.tsx";
export { DayBars, type DayBar, type DayBarsProps } from "./frames/DayBars.tsx";
export { LineChart, type LineChartProps, type LinePoint } from "./frames/LineChart.tsx";
export { MonthBars, type MonthBar, type MonthBarsProps } from "./frames/MonthBars.tsx";
export { PostPreviewCard, type PostPreviewCardProps } from "./frames/PostPreviewCard.tsx";
export {
  WhatsAppBubble,
  WhatsAppDate,
  WhatsAppHeader,
  WhatsAppMock,
  type WhatsAppBubbleProps,
  type WhatsAppMockProps,
} from "./frames/WhatsAppMock.tsx";
// Controls, marks and media controls (coverage C1)
export { MonthGrid, MonthTile, type MonthGridProps, type MonthTileProps } from "./choices/MonthTile.tsx";
export { StepConnector, StepFlow, StepFlowItem, type StepFlowItemProps, type StepFlowProps } from "./status/StepFlow.tsx";
export { LogoPreview, Swatch, SwatchRow, type LogoPreviewProps, type SwatchProps, type SwatchRowProps } from "./status/Swatch.tsx";
export { AudioPlayer, formatDuration, type AudioPlayerProps } from "./status/AudioPlayer.tsx";
// Coverage C2: content (lists and surfaces)
export { Breadcrumb, type BreadcrumbItem, type BreadcrumbProps } from "./lists/Breadcrumb.tsx";
export {
  ChannelList,
  ChannelListGroup,
  ChannelListItem,
  type ChannelListGroupProps,
  type ChannelListItemProps,
  type ChannelListProps,
} from "./lists/ChannelList.tsx";
export { Divider } from "./lists/Divider.tsx";
export {
  MessageDay,
  MessageList,
  MessageMention,
  MessageRow,
  type MessageListProps,
  type MessageRowProps,
} from "./lists/MessageRow.tsx";
export { CropTarget, type CropTargetProps } from "./surfaces/CropTarget.tsx";
export { MediaCard, type MediaCardProps } from "./surfaces/MediaCard.tsx";
export { Thumb, ThumbPlaceholder, type ThumbPlaceholderProps, type ThumbProps, type ThumbSize } from "./surfaces/Thumb.tsx";
export { SpritePhoto, type SpriteCell, type SpritePhotoProps, type SpriteSheet } from "./surfaces/SpritePhoto.tsx";
// Settings pages (P2-T11)
export { SettingRow, WithUnit, type SettingRowProps, type WithUnitProps } from "./lists/SettingRow.tsx";
export { SettingsLayout, SettingsNavRoutingProvider, type SettingsLayoutProps, type SettingsNavRouting, type SettingsSectionId } from "./shells/SettingsLayout.tsx";
