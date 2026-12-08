import 'package:flutter/material.dart';
import 'package:hooks_riverpod/hooks_riverpod.dart';

import '../theme/theme.dart';
import 'agent_placement_copy.dart';
import 'agent_placement_provider.dart';
import 'agent_placement_records.dart';

/// "Where Scout works" on an agent's profile: a read-only view of the
/// placement (This Mac or Cloud, and what a cloud agent is doing). It shows nothing for an agent with no placement head (that agent
/// works on a Mac and has no cloud settings to show), and the phone never
/// changes the placement: that stays on the Mac.
class WhereAgentWorksCard extends ConsumerWidget {
  const WhereAgentWorksCard({
    required this.agentPubkey,
    required this.agentName,
    super.key,
  });

  final String agentPubkey;
  final String agentName;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final placement = ref
        .watch(agentPlacementProvider(agentPubkey.toLowerCase()))
        .asData
        ?.value;
    if (placement == null) return const SizedBox.shrink();
    return WhereAgentWorksView(placement: placement, agentName: agentName);
  }
}

/// The card itself, drawn from a placement. Split out so it can be drawn with
/// any placement.
class WhereAgentWorksView extends StatelessWidget {
  const WhereAgentWorksView({
    required this.placement,
    required this.agentName,
    super.key,
  });

  final AgentPlacement placement;
  final String agentName;

  @override
  Widget build(BuildContext context) {
    final tokens = context.mobileTokens;
    final typography = context.mobileTypography;
    final inCloud = placement.inCloud;
    final badge = inCloud ? agentStatusLabel(placement.status) : null;
    final line = inCloud ? agentStatusLine(placement.status) : null;
    final setup = inCloud ? cloudSetupLabel(placement.cloudModel) : null;

    return Container(
      key: const ValueKey('where-agent-works-card'),
      margin: const EdgeInsets.only(top: Grid.xxs),
      padding: const EdgeInsets.all(Grid.gutter),
      decoration: BoxDecoration(
        color: tokens.paper,
        border: Border.all(color: tokens.line),
        borderRadius: BorderRadius.circular(Radii.companyCard),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            header: true,
            child: Text(
              whereAgentWorksTitle(agentName).toUpperCase(),
              style: typography.companySection.copyWith(color: tokens.muted),
            ),
          ),
          const SizedBox(height: Grid.twelve),
          _HomeSegments(inCloud: inCloud),
          if (setup != null) ...[
            const SizedBox(height: Grid.twelve),
            Text(setup, style: typography.body.copyWith(color: tokens.muted)),
          ],
          if (badge != null || line != null) ...[
            const SizedBox(height: Grid.xxs),
            Wrap(
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: Grid.xxs,
              runSpacing: Grid.half,
              children: [
                if (badge != null)
                  _Pill(
                    key: const ValueKey('where-agent-works-status'),
                    label: badge,
                    background: tokens.soft,
                    foreground: tokens.ink,
                  ),
                if (line != null)
                  Text(
                    line,
                    style: typography.body.copyWith(color: tokens.muted),
                  ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

class _HomeSegments extends StatelessWidget {
  const _HomeSegments({required this.inCloud});

  final bool inCloud;

  @override
  Widget build(BuildContext context) {
    final tokens = context.mobileTokens;
    return Semantics(
      label: 'Works in',
      value: inCloud ? agentHomeCloudLabel : agentHomeMacLabel,
      child: ExcludeSemantics(
        child: Container(
          key: const ValueKey('where-agent-works-segments'),
          padding: const EdgeInsets.all(Grid.half),
          decoration: BoxDecoration(
            color: tokens.soft,
            borderRadius: BorderRadius.circular(Radii.field),
          ),
          child: Row(
            children: [
              Expanded(
                child: _Segment(label: agentHomeMacLabel, selected: !inCloud),
              ),
              Expanded(
                child: _Segment(label: agentHomeCloudLabel, selected: inCloud),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Segment extends StatelessWidget {
  const _Segment({required this.label, required this.selected});

  final String label;
  final bool selected;

  @override
  Widget build(BuildContext context) {
    final tokens = context.mobileTokens;
    return Container(
      alignment: Alignment.center,
      padding: const EdgeInsets.symmetric(vertical: Grid.xxs),
      decoration: BoxDecoration(
        color: selected ? tokens.paper : Colors.transparent,
        borderRadius: BorderRadius.circular(Radii.md),
        border: selected ? Border.all(color: tokens.line) : null,
      ),
      child: Text(
        label,
        style: context.mobileTypography.identityName.copyWith(
          color: selected ? tokens.ink : tokens.muted,
          fontWeight: selected ? FontWeight.w700 : FontWeight.w500,
        ),
      ),
    );
  }
}

class _Pill extends StatelessWidget {
  const _Pill({
    required this.label,
    required this.background,
    required this.foreground,
    super.key,
  });

  final String label;
  final Color background;
  final Color foreground;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: Grid.twelve,
        vertical: Grid.half,
      ),
      decoration: BoxDecoration(
        color: background,
        borderRadius: BorderRadius.circular(Radii.full),
      ),
      child: Text(
        label,
        style: context.mobileTypography.identityName.copyWith(
          color: foreground,
        ),
      ),
    );
  }
}
