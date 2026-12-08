import * as React from "react";
import { useNavigate } from "@tanstack/react-router";
import {
  depthGuideActionsEqual,
  numberArrayEqual,
  reactionsEqual,
  tagsEqual,
} from "@/features/messages/lib/messageRowEquality";
import {
  assertCanSendMessageToChannel,
  canSendMessageToChannel,
} from "@/features/messages/lib/canSendToChannel";
import { getThreadReference } from "@/features/messages/lib/threading";
import type { TimelineMessage } from "@/features/messages/types";
import { useKnownAgentPubkeys } from "@/features/agents/useKnownAgentPubkeys";
import { MessageReactions } from "@/features/messages/ui/MessageReactions";
import { MessageAuthorWithIndicators } from "@/features/messages/ui/MessageAuthorWithIndicators";
import { IdentityLabelText } from "@/features/profile/ui/IdentityLabelText";
import { useReactionHandler } from "@/features/messages/ui/useReactionHandler";
import type { UserProfileLookup } from "@/features/profile/lib/identity";
import { UserProfilePopover } from "@/features/profile/ui/UserProfilePopover";
import {
  getThreadReplyAvatarCenterRem,
  getThreadReplyAvatarCenterYRem,
  getThreadReplyDescendantRailStartYRem,
  getThreadReplyConnectorLayout,
  getThreadReplyIndentRem,
  threadReplyLength,
  THREAD_REPLY_LINE_WIDTH_REM,
} from "@/features/messages/lib/threadTreeLayout";
import {
  KIND_ASK_ACTION,
  KIND_HUDDLE_STARTED,
  KIND_STREAM_MESSAGE,
  KIND_STREAM_MESSAGE_V2,
  KIND_STREAM_MESSAGE_DIFF,
  KIND_WORK_ITEM_HEAD,
} from "@/shared/constants/kinds";
import { AskActionAttachment } from "@/features/messages/ui/AskActionAttachment";
import { askIdFromAction } from "@/features/company-asks/askRecords";
import { getWorkspaceFileAuthorPubkey } from "@/features/workarea/workspaceFileAuthor";
import { getConfigNudgeAuthorPubkey } from "@/features/messages/ui/configNudgeAuthPubkey";
import { cn } from "@/shared/lib/cn";
import { useMeasuredCssVariable } from "@/shared/layout/useMeasuredCssVariable";
import { normalizePubkey } from "@/shared/lib/pubkey";
import { useChannelNavigation } from "@/shared/context/ChannelNavigationContext";
import { parseImetaTags } from "@/shared/ui/markdown/parseImeta";
import { useMessageEmoji } from "@/features/messages/lib/useMessageEmoji";
import { MessageStepChips } from "./MessageStepChips";
import { parseWaveMessageContent } from "@/features/messages/lib/waveMessage";
import { resolveSnapshotSharedBy } from "@/features/messages/lib/snapshotSharedBy";
import { resolveMentionProps } from "@/shared/lib/resolveMentionNames";
import type { VideoReviewContext } from "@/shared/ui/VideoPlayer";
import { VideoReviewCommentMarkdown } from "@/shared/ui/VideoReviewCommentMarkdown";
import { MessageActionBar } from "./MessageActionBar";
import { editMessage } from "@/shared/api/tauri";
import { hasLinkPreviewSuppression } from "@/features/messages/lib/formatTimelineMessages";
import { toast } from "sonner";
import { MessageAgentOwner } from "./MessageAgentOwner";
import { MessageAvatar } from "./MessageAvatar";
import {
  profileJobTitle,
  useMemberJobTitle,
} from "@/features/company-team/useMemberJobTitle";
import { MessageAuthorText, MessageHeaderRow } from "./MessageHeader";
import { MessageTimestamp } from "./MessageTimestamp";
import { SentFromThreadLine } from "./SentFromThreadLine";
import { WaveMessageAttachment } from "./WaveMessageAttachment";
import { WorkItemReferenceCard } from "@/features/clients/ui/WorkItemReferenceCard";
import { MoneyRailMessageAttachment } from "@/features/cofounder/ui/MoneyRailMessageAttachment";
import { paymentLinkIdFromTags } from "@/features/cofounder/moneyRails";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/shared/ui/tooltip";
import { useMessageAgentAddressPrefix } from "./MessageAgentAddressPrefix";
import { useCompanyTeamMemberQuery } from "@/features/company-team/teamRelay";
const DiffMessage = React.lazy(() => import("./DiffMessage"));
const DiffMessageExpanded = React.lazy(() => import("./DiffMessageExpanded"));

export type ThreadDepthGuideAction = {
  active?: boolean;
  depth: number;
  label: string;
  message: TimelineMessage;
};
export const MessageRow = React.memo(
  function MessageRow({
    channelId = null,
    currentPubkey,
    collapseDepthGuideActions,
    connectDescendants = false,
    depthGuideDepths,
    highlighted = false,
    highlightDescendantRail = false,
    highlightReplyConnector = false,
    highlightThreadLineDepths,
    hoverBackground = true,
    hideAgentAccessBadge = false,
    actionBarPlacement = "floating",
    collapseDescendantsLabel,
    isFollowingThread,
    isContinuation = false,
    isFollowedByContinuation = false,
    isUnread,
    layoutVariant = "default",
    message,
    onCollapseDepthGuide,
    onCollapseDepthGuideHoverChange,
    onCollapseDescendants,
    onCollapseDescendantsHoverChange,
    onDelete,
    onEdit,
    onFollowThread,
    onMarkUnread,
    onMarkRead,
    onToggleReaction,
    onReply,
    onSendToChannel,
    onEntranceComplete,
    playEntrance = false,
    onUnfollowThread,
    profiles,
    searchQuery,
    showDepthGuides = true,
    videoReviewCommentRootId,
    videoReviewContext,
  }: {
    channelId?: string | null;
    currentPubkey?: string;
    collapseDepthGuideActions?: ReadonlyArray<ThreadDepthGuideAction>;
    connectDescendants?: boolean;
    depthGuideDepths?: ReadonlyArray<number>;
    highlighted?: boolean;
    highlightDescendantRail?: boolean;
    highlightReplyConnector?: boolean;
    highlightThreadLineDepths?: ReadonlyArray<number>;
    hoverBackground?: boolean;
    hideAgentAccessBadge?: boolean;
    actionBarPlacement?: "floating" | "inside";
    collapseDescendantsLabel?: string;
    isFollowingThread?: boolean;
    isContinuation?: boolean;
    /** The next row continues this author's run, so the two rows sit tight. */
    isFollowedByContinuation?: boolean;
    isUnread?: boolean;
    layoutVariant?: "default" | "thread-reply";
    message: TimelineMessage;
    onCollapseDepthGuide?: (message: TimelineMessage) => void;
    onCollapseDepthGuideHoverChange?: (
      message: TimelineMessage,
      hovered: boolean,
    ) => void;
    onCollapseDescendants?: (message: TimelineMessage) => void;
    onCollapseDescendantsHoverChange?: (
      message: TimelineMessage,
      hovered: boolean,
    ) => void;
    onDelete?: (message: TimelineMessage) => void;
    onEdit?: (message: TimelineMessage) => void;
    onFollowThread?: (message: TimelineMessage) => void;
    onMarkUnread?: (message: TimelineMessage) => void;
    onMarkRead?: (message: TimelineMessage) => void;
    onToggleReaction?: (
      message: TimelineMessage,
      emoji: string,
      remove: boolean,
    ) => Promise<void>;
    onReply?: (message: TimelineMessage) => void;
    onSendToChannel?: (message: TimelineMessage) => Promise<void>;
    onUnfollowThread?: (message: TimelineMessage) => void;
    onEntranceComplete?: (messageId: string) => void;
    playEntrance?: boolean;
    profiles?: UserProfileLookup;
    searchQuery?: string;
    showDepthGuides?: boolean;
    videoReviewCommentRootId?: string;
    videoReviewContext?: VideoReviewContext;
  }) {
    const navigate = useNavigate();
    const paymentLinkId = paymentLinkIdFromTags(message.tags);
    // Keep the transient send state with its timestamp rather than collapsing
    // it into a grouped message row with no header.
    const isDisplayedAsContinuation = isContinuation && !message.pending;
    const [expandedDiffId, setExpandedDiffId] = React.useState<string | null>(
      null,
    );
    const linkPreviewsSuppressed = hasLinkPreviewSuppression(message.tags);
    const removeLinkPreviewsForEveryone =
      channelId && onEdit && !message.pending && !linkPreviewsSuppressed
        ? async () => {
            const tags = message.tags ?? [];
            try {
              await editMessage(
                channelId,
                message.id,
                message.body,
                tags.filter((tag) => tag[0] === "imeta"),
                tags.filter((tag) => tag[0] === "emoji"),
                undefined,
                true,
                tags.filter((tag) => tag[0] === "mention"),
              );
            } catch (error) {
              toast.error(
                `Failed to remove previews: ${error instanceof Error ? error.message : String(error)}`,
              );
              throw error;
            }
          }
        : undefined;
    const [badgeBurstEmoji, setBadgeBurstEmoji] = React.useState<string | null>(
      null,
    );
    const handleEntranceAnimationEnd = React.useCallback(
      (event: React.AnimationEvent<HTMLElement>) => {
        if (
          playEntrance &&
          event.animationName === "motion-enter-conversation"
        ) {
          onEntranceComplete?.(message.id);
        }
      },
      [message.id, onEntranceComplete, playEntrance],
    );
    const {
      reactions,
      canToggle: canToggleReactions,
      pending: reactionPending,
      errorMessage: reactionErrorMessage,
      select: handleReactionSelect,
    } = useReactionHandler(message, onToggleReaction);
    // The hover/focus action rail is absolutely positioned over the row, so it
    // takes no layout space of its own. Its rendered footprint is published as
    // `--message-action-rail-width` on the row; the Colony 3.0 header does not
    // reserve it (the bar floats above the row), but descendants may read it.
    const articleRef = React.useRef<HTMLElement | null>(null);
    const actionRailMeasureRef = useMeasuredCssVariable({
      cssVariable: "--message-action-rail-width",
      dimension: "inline",
      resetValue: "0px",
      targetRef: articleRef,
    });
    const sendToChannelAllowed = canSendMessageToChannel(
      message,
      currentPubkey,
      profiles,
    );
    const handleSendToChannel = React.useCallback(
      async (target: TimelineMessage) => {
        assertCanSendMessageToChannel(target, currentPubkey, profiles);
        await onSendToChannel?.(target);
      },
      [currentPubkey, onSendToChannel, profiles],
    );
    const handleRaiseAsk = React.useCallback(
      (target: TimelineMessage) => {
        if (!channelId) return;
        const threadRootEventId =
          getThreadReference(target.tags ?? []).rootId ?? target.id;
        void navigate({
          to: "/asks/new",
          search: { channelId, threadRootEventId },
        });
      },
      [channelId, navigate],
    );
    const { mentionNames, mentionPubkeysByName } = React.useMemo(
      () => resolveMentionProps(message.tags, profiles, message.body),
      [profiles, message.tags, message.body],
    );
    // "Is this pubkey an agent" = the community-scoped baseline every surface
    // shares (managed ∪ relay) plus the pubkey's own profile `isAgent` flag from this surface's lookup. Both are per-pubkey
    // O(1) checks — no per-row rescan of `profiles` (that duplicated parent
    // work in every mounted row and re-ran on each profile-lookup change).
    const knownAgentPubkeys = useKnownAgentPubkeys();
    const isKnownAgentPubkey = React.useCallback(
      (pubkey: string) => {
        const normalized = normalizePubkey(pubkey);
        return (
          knownAgentPubkeys.has(normalized) ||
          profiles?.[normalized]?.isAgent === true
        );
      },
      [knownAgentPubkeys, profiles],
    );
    const profilePopoverRole =
      message.role === "bot" ||
      (message.pubkey && isKnownAgentPubkey(message.pubkey))
        ? "bot"
        : message.role;
    const memberQuery = useCompanyTeamMemberQuery(
      message.pubkey ?? "",
      Boolean(
        message.pubkey && !message.pending && profilePopoverRole === "bot",
      ),
    );
    const employeeStatus =
      memberQuery.data?.kind === "employee" &&
      (memberQuery.data.position?.head.status === "paused" ||
        memberQuery.data.position?.head.status === "terminated")
        ? memberQuery.data.position.head.status
        : null;
    const employeeStatusLabel =
      employeeStatus === "paused" ? "Paused" : "Terminated";
    const employeeReason = memberQuery.data?.position?.head.reason;
    const agentMentionPubkeysByName = React.useMemo(() => {
      if (!mentionPubkeysByName) {
        return undefined;
      }
      const values: Record<string, string> = {};
      for (const [name, pubkey] of Object.entries(mentionPubkeysByName)) {
        if (isKnownAgentPubkey(pubkey)) {
          values[name] = pubkey;
        }
      }
      return Object.keys(values).length > 0 ? values : undefined;
    }, [isKnownAgentPubkey, mentionPubkeysByName]);
    const agentAddressPrefix = useMessageAgentAddressPrefix({
      profiles,
      body: message.body,
      tags: message.tags,
      mentionNames,
      mentionPubkeysByName,
      isKnownAgentPubkey,
    });
    const imetaByUrl = React.useMemo(
      () => (message.tags ? parseImetaTags(message.tags) : undefined),
      [message.tags],
    );
    const snapshotSharedBy = React.useMemo(
      () =>
        resolveSnapshotSharedBy(
          { signerPubkey: message.signerPubkey },
          profiles,
        ),
      [message.signerPubkey, profiles],
    );

    const { customEmoji, emojiOnly } = useMessageEmoji(
      message.body,
      message.tags,
    );
    const bodyOffsetClass = emojiOnly ? "mt-1" : "mt-1.5";

    const { nonDmChannelNames: channelNames } = useChannelNavigation();

    const indentRem = getThreadReplyIndentRem(message.depth);
    const descendantGuideOffsetRem = connectDescendants
      ? getThreadReplyAvatarCenterRem(message.depth)
      : null;
    const replyConnector = React.useMemo(() => {
      return getThreadReplyConnectorLayout(message.depth);
    }, [message.depth]);
    const depthGuideItems = React.useMemo(() => {
      const depths =
        depthGuideDepths ??
        Array.from(
          { length: Math.max(0, message.depth - 1) },
          (_, index) => index + 1,
        );

      return depths.map((depth) => ({
        depth,
        offset: getThreadReplyAvatarCenterRem(depth),
      }));
    }, [depthGuideDepths, message.depth]);
    const handleCollapseDescendants = React.useCallback(
      (event: React.MouseEvent<HTMLButtonElement>) => {
        event.preventDefault();
        event.stopPropagation();
        onCollapseDescendants?.(message);
      },
      [message, onCollapseDescendants],
    );
    const handleCollapseDescendantsHoverChange = React.useCallback(
      (hovered: boolean) => {
        onCollapseDescendantsHoverChange?.(message, hovered);
      },
      [message, onCollapseDescendantsHoverChange],
    );
    const handleCollapseDepthGuide = React.useCallback(
      (
        event: React.MouseEvent<HTMLButtonElement>,
        targetMessage: TimelineMessage,
      ) => {
        event.preventDefault();
        event.stopPropagation();
        onCollapseDepthGuide?.(targetMessage);
      },
      [onCollapseDepthGuide],
    );
    const handleCollapseDepthGuideHoverChange = React.useCallback(
      (targetMessage: TimelineMessage, hovered: boolean) => {
        onCollapseDepthGuideHoverChange?.(targetMessage, hovered);
      },
      [onCollapseDepthGuideHoverChange],
    );
    const collapseDepthGuideActionsByDepth = React.useMemo(() => {
      if (!collapseDepthGuideActions?.length) {
        return new Map<number, ThreadDepthGuideAction>();
      }

      return new Map(
        collapseDepthGuideActions.map((action) => [action.depth, action]),
      );
    }, [collapseDepthGuideActions]);
    const getTag = (name: string) =>
      message.tags?.find((tag) => tag[0] === name)?.[1];

    const renderBody = () => {
      if (paymentLinkId)
        return (
          <>
            {message.body.trim() ? (
              <p className="mb-2 mt-1 text-message">{message.body}</p>
            ) : null}
            <MoneyRailMessageAttachment
              channelId={channelId}
              linkId={paymentLinkId}
            />
          </>
        );
      const hasWorkItemReference = message.tags?.some(
        (tag) =>
          tag[0] === "a" && tag[1]?.startsWith(`${KIND_WORK_ITEM_HEAD}:`),
      );
      if (
        message.kind === KIND_STREAM_MESSAGE &&
        message.body.trim() === "" &&
        hasWorkItemReference
      ) {
        return (
          <WorkItemReferenceCard
            channelId={channelId}
            message={message}
            profiles={profiles}
          />
        );
      }

      switch (message.kind) {
        case KIND_STREAM_MESSAGE_DIFF:
          return (
            <React.Suspense
              fallback={
                <div className="p-3 text-sm text-muted-foreground">
                  Loading diff…
                </div>
              }
            >
              <DiffMessage
                commitSha={getTag("commit")}
                content={message.body}
                description={getTag("description")}
                filePath={getTag("file")}
                onExpand={() => {
                  setExpandedDiffId(message.id);
                }}
                repoUrl={getTag("repo")}
                searchQuery={searchQuery}
                truncated={getTag("truncated") === "true"}
              />
            </React.Suspense>
          );
        case KIND_HUDDLE_STARTED:
          // Huddles are gone; sessions recorded earlier stay as a plain line.
          return (
            <p className="mt-1 text-sm text-muted-foreground">
              Started a huddle.
            </p>
          );
        case KIND_ASK_ACTION: {
          const askId = askIdFromAction(message.body);
          return askId ? (
            <AskActionAttachment
              askId={askId}
              channelId={channelId}
              currentPubkey={currentPubkey}
              messageBody={message.body}
              profiles={profiles}
            />
          ) : (
            <p role="alert">This ask request could not be read.</p>
          );
        }
        default: {
          const waveMessage = parseWaveMessageContent(message.body);
          if (waveMessage) {
            return (
              <WaveMessageAttachment
                fallbackText={waveMessage.fallbackText}
                searchQuery={searchQuery}
              />
            );
          }

          return (
            <VideoReviewCommentMarkdown
              channelNames={channelNames}
              className={cn(
                "max-w-full text-message",
                emojiOnly &&
                  "text-4xl leading-tight [&_p]:leading-tight [&_img[data-custom-emoji]]:h-[1.45em] [&_img[data-custom-emoji]]:align-middle [&_button:has(img[data-custom-emoji])]:align-middle",
              )}
              // Only pass the author pubkey for agent-authored messages so
              // config-nudge cards can authenticate the sender. Uses the
              // raw event signer (signerPubkey), not a relay-delegated display
              // author, because the agent itself must have signed the card.
              configNudgeAuthorPubkey={getConfigNudgeAuthorPubkey(
                message,
                isKnownAgentPubkey,
              )}
              workspaceAgentPubkey={getWorkspaceFileAuthorPubkey(
                message,
                isKnownAgentPubkey,
              )}
              content={message.body}
              messageId={message.id}
              linkPreviewsSuppressed={linkPreviewsSuppressed}
              linkPreviewTags={message.tags}
              leadingInlineContent={agentAddressPrefix}
              onRemoveLinkPreviewsForEveryone={removeLinkPreviewsForEveryone}
              customEmoji={customEmoji}
              imetaByUrl={imetaByUrl}
              agentMentionPubkeysByName={agentMentionPubkeysByName}
              mentionNames={mentionNames}
              mentionPubkeysByName={mentionPubkeysByName}
              searchQuery={searchQuery}
              snapshotSharedBy={snapshotSharedBy}
              videoReviewCommentRootId={videoReviewCommentRootId}
              videoReviewContext={videoReviewContext}
              messageFences
            />
          );
        }
      }
    };

    const isThreadReplyLayout = layoutVariant === "thread-reply";
    const guideBleedRem = isThreadReplyLayout ? 0.25 : 0;

    const avatarNode = (
      <MessageAvatar
        author={message.author}
        avatarUrl={message.avatarUrl ?? null}
        pubkey={message.pubkey}
        hideAgentAccessBadge={hideAgentAccessBadge}
        isAgent={Boolean(message.isAgent)}
        isThreadReply={isThreadReplyLayout}
        respondTo={message.respondTo}
        sizePx={
          isThreadReplyLayout ? (message.depth <= 1 ? 40 : 36) : undefined
        }
      />
    );

    const continuationTimestampGutter = (
      <div
        aria-hidden="true"
        className={cn(
          "flex w-[calc(40*var(--colony-px))] shrink-0 justify-end items-start pt-0.5",
          isThreadReplyLayout ? "self-start" : "self-stretch",
        )}
      >
        <MessageTimestamp
          className="opacity-0 transition-opacity group-hover/message:opacity-100 group-focus-within/message:opacity-100"
          createdAt={message.createdAt}
          hideDayPeriod
        />
      </div>
    );

    const avatarGutterNode = isDisplayedAsContinuation ? (
      continuationTimestampGutter
    ) : message.pubkey ? (
      <UserProfilePopover
        pubkey={message.pubkey}
        role={profilePopoverRole}
        botIdenticonValue={message.author}
        triggerAriaLabel={`Open profile for ${message.author}`}
        triggerClassName="rounded-full focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
      >
        <div aria-hidden="true" className="flex shrink-0 items-start">
          {avatarNode}
        </div>
      </UserProfilePopover>
    ) : (
      <div className="flex shrink-0 items-start">{avatarNode}</div>
    );

    const authorText = message.authorIdentity ? (
      <IdentityLabelText label={message.authorIdentity} />
    ) : (
      message.author
    );
    const authorNode = message.pubkey ? (
      <MessageAuthorText hoverUnderline>{authorText}</MessageAuthorText>
    ) : (
      <MessageAuthorText as="h3">{authorText}</MessageAuthorText>
    );
    const positionTitle = useMemberJobTitle(message.pubkey, !message.pending);
    // Their own title on the profile first, then the team position.
    const jobTitle =
      profileJobTitle(
        message.pubkey ? profiles?.[normalizePubkey(message.pubkey)] : null,
      ) ?? positionTitle;
    const selfName = currentPubkey
      ? profiles?.[normalizePubkey(currentPubkey)]?.displayName
      : null;
    const agentOwnerNode = (
      <MessageAgentOwner
        isAgent={Boolean(message.isAgent)}
        jobTitle={jobTitle}
        ownerLabel={message.authorIdentity ? null : message.ownerLabel}
        ownerPubkey={message.ownerPubkey}
        selfName={selfName}
      />
    );

    const actionBarNode = (
      <div
        className={cn(
          "absolute right-4 top-1 z-10 sm:pointer-events-none",
          actionBarPlacement === "floating"
            ? "sm:top-[calc(var(--c3c-bar-top)*var(--colony-px))]"
            : "sm:top-1 sm:translate-y-0",
        )}
      >
        <MessageActionBar
          channelId={channelId}
          ref={actionRailMeasureRef}
          isFollowingThread={isFollowingThread}
          isUnread={isUnread}
          message={message}
          onDelete={onDelete}
          onEdit={onEdit}
          onFollowThread={onFollowThread}
          onMarkUnread={onMarkUnread}
          onMarkRead={onMarkRead}
          onReactionBadgeBurstRequest={
            reactionPending ? undefined : setBadgeBurstEmoji
          }
          onReactionSelect={
            canToggleReactions ? handleReactionSelect : undefined
          }
          onRaiseAsk={
            channelId &&
            !message.pending &&
            (message.kind === KIND_STREAM_MESSAGE ||
              message.kind === KIND_STREAM_MESSAGE_V2)
              ? handleRaiseAsk
              : undefined
          }
          onReply={onReply}
          onSendToChannel={
            onSendToChannel && sendToChannelAllowed
              ? handleSendToChannel
              : undefined
          }
          onUnfollowThread={onUnfollowThread}
          profiles={profiles}
          reactionErrorMessage={reactionErrorMessage}
          reactions={reactions}
        />
      </div>
    );

    const statusMetadataNode =
      message.pending || message.edited ? (
        <>
          {message.pending ? (
            <p
              className="font-normal text-muted-foreground/70"
              data-testid="message-send-status"
            >
              Sending…
            </p>
          ) : null}
          {message.edited ? (
            <Tooltip>
              <TooltipTrigger asChild>
                <p className="text-muted-foreground/70">(edited)</p>
              </TooltipTrigger>
              <TooltipContent>This message has been edited</TooltipContent>
            </Tooltip>
          ) : null}
        </>
      ) : null;

    const inlineMetadataNode = (
      <div className="flex shrink-0 items-baseline gap-2 text-xs">
        <MessageTimestamp createdAt={message.createdAt} />
        {statusMetadataNode}
      </div>
    );

    const personaNode =
      message.personaDisplayName &&
      message.personaDisplayName !== message.author ? (
        <span className="text-xs text-muted-foreground">
          {message.personaDisplayName}
        </span>
      ) : null;

    const continuationMetadataNode =
      isDisplayedAsContinuation && statusMetadataNode ? (
        <div className="mt-0.5 flex items-baseline gap-2 text-xs">
          {statusMetadataNode}
        </div>
      ) : null;

    const headerNode = isDisplayedAsContinuation ? null : (
      // One line: the title truncates before the time ever wraps. The hover
      // action bar floats above the row, as the board draws it, so the header
      // keeps the whole row width.
      <MessageHeaderRow className="flex-nowrap">
        {message.pubkey ? (
          <MessageAuthorWithIndicators
            authorName={message.author}
            ownerPubkey={message.ownerPubkey}
            pubkey={message.pubkey}
            role={profilePopoverRole}
          >
            {authorNode}
          </MessageAuthorWithIndicators>
        ) : (
          authorNode
        )}
        {employeeStatus ? (
          <span className="rounded-md border border-border px-2 py-0.5 text-xs text-muted-foreground">
            {employeeStatusLabel}
          </span>
        ) : null}
        {agentOwnerNode}
        {inlineMetadataNode}
        {personaNode}
      </MessageHeaderRow>
    );
    const bodyContainerClass = isDisplayedAsContinuation
      ? "mt-0"
      : bodyOffsetClass;

    const messageBodyNode = (
      <>
        {employeeStatus && isDisplayedAsContinuation ? (
          <span className="mb-1 inline-flex rounded-md border border-border px-2 py-0.5 text-xs text-muted-foreground">
            {employeeStatusLabel}
          </span>
        ) : null}
        {employeeStatus && employeeReason ? (
          <p
            className="mb-1 text-xs text-muted-foreground"
            data-testid={`employee-message-status-${employeeStatus}`}
          >
            {employeeStatus === "paused" ? "Paused by manager" : "Terminated"}:{" "}
            {employeeReason}
          </p>
        ) : null}
        <SentFromThreadLine channelId={channelId} tags={message.tags} />
        {renderBody()}
        {continuationMetadataNode}
        <MessageReactions
          messageId={message.id}
          reactions={reactions}
          canToggle={canToggleReactions}
          pending={reactionPending}
          burstEmojiOnRender={badgeBurstEmoji}
          onBurstEmojiRendered={(emoji) => {
            setBadgeBurstEmoji((current) =>
              current === emoji ? null : current,
            );
          }}
          onSelect={(emoji) => {
            void handleReactionSelect(emoji);
          }}
        />
        {reactionErrorMessage ? (
          <p className="mt-1.5 text-xs text-destructive">
            {reactionErrorMessage}
          </p>
        ) : null}
        {expandedDiffId === message.id ? (
          <React.Suspense
            fallback={
              <div className="p-3 text-sm text-muted-foreground">
                Loading diff viewer…
              </div>
            }
          >
            <DiffMessageExpanded
              content={message.body}
              filePath={getTag("file")}
              onClose={() => {
                setExpandedDiffId(null);
              }}
            />
          </React.Suspense>
        ) : null}
      </>
    );

    return (
      <div
        className="relative"
        style={
          indentRem > 0
            ? { paddingLeft: threadReplyLength(indentRem) }
            : undefined
        }
      >
        {showDepthGuides && depthGuideItems.length > 0 ? (
          <div
            aria-hidden={
              collapseDepthGuideActionsByDepth.size > 0 ? undefined : true
            }
            className={cn(
              "absolute left-0",
              collapseDepthGuideActionsByDepth.size === 0 &&
                "pointer-events-none",
            )}
            style={{
              bottom: threadReplyLength(-guideBleedRem),
              top: threadReplyLength(-guideBleedRem),
            }}
          >
            {depthGuideItems.map(({ depth, offset }) => {
              const collapseAction =
                collapseDepthGuideActionsByDepth.get(depth);
              const isHighlighted =
                Boolean(collapseAction?.active) ||
                Boolean(highlightThreadLineDepths?.includes(depth));
              if (collapseAction) {
                return (
                  <React.Fragment key={`${message.id}-depth-guide-${offset}`}>
                    <div
                      aria-hidden
                      className={cn(
                        "pointer-events-none absolute bottom-0 top-0 border-l transition-[border-color]",
                        isHighlighted
                          ? "border-primary"
                          : "border-colony-border-strong",
                      )}
                      style={{
                        borderLeftWidth: threadReplyLength(
                          THREAD_REPLY_LINE_WIDTH_REM,
                        ),
                        left: threadReplyLength(offset),
                      }}
                    />
                    <button
                      aria-label={collapseAction.label}
                      className="absolute bottom-0 top-0 z-20 w-5 -translate-x-1/2 cursor-pointer rounded-full focus-visible:outline-hidden"
                      data-thread-head-id={collapseAction.message.id}
                      data-testid="thread-collapse-guide"
                      onBlur={() =>
                        handleCollapseDepthGuideHoverChange(
                          collapseAction.message,
                          false,
                        )
                      }
                      onClick={(event) =>
                        handleCollapseDepthGuide(event, collapseAction.message)
                      }
                      onFocus={() =>
                        handleCollapseDepthGuideHoverChange(
                          collapseAction.message,
                          true,
                        )
                      }
                      onMouseEnter={() =>
                        handleCollapseDepthGuideHoverChange(
                          collapseAction.message,
                          true,
                        )
                      }
                      onMouseLeave={() =>
                        handleCollapseDepthGuideHoverChange(
                          collapseAction.message,
                          false,
                        )
                      }
                      style={{ left: threadReplyLength(offset) }}
                      type="button"
                    />
                  </React.Fragment>
                );
              }

              return (
                <div
                  aria-hidden
                  className={cn(
                    "pointer-events-none absolute bottom-0 top-0 border-l transition-[border-color]",
                    isHighlighted
                      ? "border-primary"
                      : "border-colony-border-strong",
                  )}
                  key={`${message.id}-depth-guide-${offset}`}
                  style={{
                    borderLeftWidth: threadReplyLength(
                      THREAD_REPLY_LINE_WIDTH_REM,
                    ),
                    left: threadReplyLength(offset),
                  }}
                />
              );
            })}
          </div>
        ) : null}
        {showDepthGuides && descendantGuideOffsetRem !== null ? (
          <>
            <div
              aria-hidden
              className={cn(
                "pointer-events-none absolute bottom-0 z-0 border-l transition-[border-color]",
                highlightDescendantRail
                  ? "border-primary"
                  : "border-colony-border-strong",
              )}
              style={{
                bottom: threadReplyLength(-guideBleedRem),
                borderLeftWidth: threadReplyLength(THREAD_REPLY_LINE_WIDTH_REM),
                left: threadReplyLength(descendantGuideOffsetRem),
                top: threadReplyLength(getThreadReplyDescendantRailStartYRem()),
              }}
            />
            {onCollapseDescendants ? (
              <button
                aria-label={
                  collapseDescendantsLabel ?? "Collapse replies to this message"
                }
                className="absolute bottom-0 z-20 w-5 -translate-x-1/2 cursor-pointer rounded-full p-0 focus-visible:outline-hidden"
                data-thread-head-id={message.id}
                data-testid="thread-collapse-rail"
                onBlur={() => handleCollapseDescendantsHoverChange(false)}
                onClick={handleCollapseDescendants}
                onFocus={() => handleCollapseDescendantsHoverChange(true)}
                onMouseEnter={() => handleCollapseDescendantsHoverChange(true)}
                onMouseLeave={() => handleCollapseDescendantsHoverChange(false)}
                style={{
                  left: threadReplyLength(descendantGuideOffsetRem),
                  top: threadReplyLength(getThreadReplyAvatarCenterYRem()),
                }}
                type="button"
              />
            ) : null}
          </>
        ) : null}
        {showDepthGuides && replyConnector ? (
          <div
            aria-hidden
            className={cn(
              "pointer-events-none absolute left-0 top-0 rounded-bl-2xl border-b border-l transition-[border-color]",
              highlightReplyConnector
                ? "border-primary"
                : "border-colony-border-strong",
            )}
            style={{
              borderBottomWidth: threadReplyLength(THREAD_REPLY_LINE_WIDTH_REM),
              borderLeftWidth: threadReplyLength(THREAD_REPLY_LINE_WIDTH_REM),
              height: threadReplyLength(
                replyConnector.heightRem + guideBleedRem,
              ),
              left: threadReplyLength(replyConnector.parentOffsetRem),
              top: threadReplyLength(-guideBleedRem),
              width: threadReplyLength(replyConnector.widthRem),
            }}
          />
        ) : null}

        <article
          className={cn(
            "group/message relative z-10 transition-colors",
            hoverBackground ? "c3c-row" : "c3c-row--inner",
            hoverBackground &&
              (isDisplayedAsContinuation || isFollowedByContinuation) &&
              "c3c-row--tight",
            playEntrance && "motion-enter-conversation",
            "flex gap-3.5",
            isDisplayedAsContinuation ? "items-center" : "items-start",
            highlighted ? "c3c-row--highlighted" : "",
          )}
          data-message-id={message.id}
          data-testid="message-row"
          onAnimationEnd={handleEntranceAnimationEnd}
          ref={articleRef}
        >
          {isThreadReplyLayout ? (
            <>
              {avatarGutterNode}
              <div className="flex min-w-0 flex-1 flex-col">
                {headerNode}
                <div
                  className={cn(bodyContainerClass, "c3c-body")}
                  data-testid="message-body"
                >
                  <MessageStepChips
                    agentPubkey={message.isAgent ? message.pubkey : undefined}
                    tags={message.tags}
                  />
                  {messageBodyNode}
                </div>
              </div>
            </>
          ) : (
            <>
              {avatarGutterNode}
              <div className="flex min-w-0 flex-1 flex-col">
                {headerNode}
                <div
                  className={cn(bodyContainerClass, "c3c-body")}
                  data-testid="message-body"
                >
                  <MessageStepChips
                    agentPubkey={message.isAgent ? message.pubkey : undefined}
                    tags={message.tags}
                  />
                  {messageBodyNode}
                </div>
              </div>
            </>
          )}
          {actionBarNode}
        </article>
      </div>
    );
    // Callbacks (onReply, onToggleReaction) intentionally excluded: inline arrows
    // from parent create new refs every render — including them defeats memo.
  },
  (prev, next) =>
    prev.message.id === next.message.id &&
    prev.message.pubkey === next.message.pubkey &&
    prev.message.body === next.message.body &&
    prev.message.author === next.message.author &&
    prev.message.authorIdentity?.text === next.message.authorIdentity?.text &&
    prev.message.authorIdentity?.ownerTooltip ===
      next.message.authorIdentity?.ownerTooltip &&
    prev.message.isAgent === next.message.isAgent &&
    prev.message.ownerPubkey === next.message.ownerPubkey &&
    prev.message.ownerLabel === next.message.ownerLabel &&
    prev.message.avatarUrl === next.message.avatarUrl &&
    prev.message.accent === next.message.accent &&
    // The header timestamp and hover gutter both derive from createdAt (the
    // old `time` prop was the same value pre-formatted; this row reads neither).
    prev.message.createdAt === next.message.createdAt &&
    prev.message.depth === next.message.depth &&
    prev.message.kind === next.message.kind &&
    prev.message.pending === next.message.pending &&
    prev.message.edited === next.message.edited &&
    // Value comparisons, not identity: these arrays are rebuilt with fresh
    // identities on every ingest/refetch even when unchanged — identity
    // checks made every row re-render on every streamed event in an open
    // thread (see messageRowEquality.ts).
    reactionsEqual(prev.message.reactions, next.message.reactions) &&
    tagsEqual(prev.message.tags, next.message.tags) &&
    prev.message.role === next.message.role &&
    prev.message.personaDisplayName === next.message.personaDisplayName &&
    prev.currentPubkey === next.currentPubkey &&
    depthGuideActionsEqual(
      prev.collapseDepthGuideActions,
      next.collapseDepthGuideActions,
    ) &&
    prev.collapseDescendantsLabel === next.collapseDescendantsLabel &&
    prev.connectDescendants === next.connectDescendants &&
    numberArrayEqual(prev.depthGuideDepths, next.depthGuideDepths) &&
    prev.highlightDescendantRail === next.highlightDescendantRail &&
    prev.highlighted === next.highlighted &&
    prev.highlightReplyConnector === next.highlightReplyConnector &&
    numberArrayEqual(
      prev.highlightThreadLineDepths,
      next.highlightThreadLineDepths,
    ) &&
    prev.hoverBackground === next.hoverBackground &&
    prev.hideAgentAccessBadge === next.hideAgentAccessBadge &&
    prev.isContinuation === next.isContinuation &&
    prev.isFollowedByContinuation === next.isFollowedByContinuation &&
    prev.isFollowingThread === next.isFollowingThread &&
    prev.isUnread === next.isUnread &&
    prev.layoutVariant === next.layoutVariant &&
    prev.onCollapseDepthGuide === next.onCollapseDepthGuide &&
    prev.onCollapseDepthGuideHoverChange ===
      next.onCollapseDepthGuideHoverChange &&
    prev.onCollapseDescendants === next.onCollapseDescendants &&
    prev.onCollapseDescendantsHoverChange ===
      next.onCollapseDescendantsHoverChange &&
    prev.onEntranceComplete === next.onEntranceComplete &&
    prev.playEntrance === next.playEntrance &&
    prev.onSendToChannel === next.onSendToChannel &&
    prev.profiles === next.profiles &&
    prev.searchQuery === next.searchQuery &&
    prev.videoReviewCommentRootId === next.videoReviewCommentRootId &&
    prev.videoReviewContext === next.videoReviewContext,
);

MessageRow.displayName = "MessageRow";
