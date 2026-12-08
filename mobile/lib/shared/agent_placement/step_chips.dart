import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../theme/theme.dart';
import 'agent_placement_copy.dart';

const _stepTag = 'colony_step';
const _moreTag = 'colony_steps_more';
const _cloudPlace = 'cloud';
const _maxSteps = 3;

/// One tool step of a cloud agent: its label. Every step ran in the cloud.
class StepChip {
  const StepChip({required this.label});

  final String label;
}

/// The steps a reply carries: up to three chips, and how many more ran.
class StepChips {
  const StepChips({required this.steps, this.more = 0});

  final List<StepChip> steps;
  final int more;
}

/// Reads `["colony_step", label, "cloud"]` tags in the order they came, at most
/// three, plus `["colony_steps_more", n]`. A tag that breaks the shape is
/// skipped, and so is a step of the scrapped Mac lending (`"mac"`). Null when
/// the message carries no step.
StepChips? stepChipsFromTags(List<List<String>> tags) {
  final steps = <StepChip>[];
  var more = 0;
  for (final tag in tags) {
    if (tag.length >= 3 && tag[0] == _stepTag) {
      final label = tag[1].trim();
      if (label.isEmpty || tag[2] != _cloudPlace || steps.length >= _maxSteps) {
        continue;
      }
      steps.add(StepChip(label: label));
    } else if (tag.length >= 2 && tag[0] == _moreTag) {
      final parsed = int.tryParse(tag[1]);
      if (parsed != null && parsed > 0) more = parsed;
    }
  }
  return steps.isEmpty ? null : StepChips(steps: steps, more: more);
}

/// The chips above a reply (board 10.4): the label, then "in the cloud".
class StepChipWrap extends StatelessWidget {
  const StepChipWrap({required this.chips, super.key});

  final StepChips chips;

  @override
  Widget build(BuildContext context) {
    final tokens = context.mobileTokens;
    return Padding(
      padding: const EdgeInsets.only(bottom: Grid.half),
      child: Wrap(
        key: const ValueKey('step-chips'),
        spacing: Grid.half,
        runSpacing: Grid.half,
        children: [
          for (final step in chips.steps) _Chip(step: step),
          if (chips.more > 0)
            Container(
              key: const ValueKey('step-chips-more'),
              padding: const EdgeInsets.symmetric(
                horizontal: Grid.xxs,
                vertical: Grid.half,
              ),
              child: Text(
                moreSteps(chips.more),
                style: context.mobileTypography.metadata.copyWith(
                  color: tokens.muted,
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _Chip extends StatelessWidget {
  const _Chip({required this.step});

  final StepChip step;

  @override
  Widget build(BuildContext context) {
    final tokens = context.mobileTokens;
    final typography = context.mobileTypography;
    return Semantics(
      container: true,
      label: '${step.label} $inTheCloudStep',
      child: ExcludeSemantics(
        child: Container(
          key: const ValueKey('step-chip-cloud'),
          constraints: const BoxConstraints(maxWidth: 320),
          padding: const EdgeInsets.symmetric(
            horizontal: Grid.xxs,
            vertical: Grid.half,
          ),
          decoration: BoxDecoration(
            color: tokens.soft,
            borderRadius: BorderRadius.circular(Radii.full),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: Text(
                  step.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: typography.identityName.copyWith(color: tokens.ink),
                ),
              ),
              const SizedBox(width: Grid.half),
              Icon(LucideIcons.cloud, size: 12, color: tokens.action),
              const SizedBox(width: Grid.quarter),
              Text(
                inTheCloudStep,
                maxLines: 1,
                style: typography.identityName.copyWith(color: tokens.action),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
