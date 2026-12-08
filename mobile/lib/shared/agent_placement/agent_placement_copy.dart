import 'agent_placement_records.dart';

/// The exact words of the cloud-agent surfaces (plan, Global Constraints).
/// One place, so the profile card, the chat header and the step chips cannot
/// drift apart.
const agentHomeMacLabel = 'This Mac';
const agentHomeCloudLabel = 'Cloud';

String whereAgentWorksTitle(String name) => 'Where $name works';

const inTheCloudLabel = 'In the cloud';

/// What a cloud agent is doing right now, as a short badge.
String? agentStatusLabel(AgentPlacementStatus? status) => switch (status) {
  AgentPlacementStatus.asleep => 'Asleep',
  AgentPlacementStatus.waking => 'Waking',
  AgentPlacementStatus.working => 'Working',
  AgentPlacementStatus.failed => 'Could not start',
  AgentPlacementStatus.outOfCredit => 'Out of AI credit',
  AgentPlacementStatus.notCloudReady || null => null,
};

/// The line beside the status badge.
String? agentStatusLine(AgentPlacementStatus? status) => switch (status) {
  AgentPlacementStatus.asleep => 'Wakes when you message',
  AgentPlacementStatus.waking => 'Starting up',
  AgentPlacementStatus.working => 'Answering now',
  AgentPlacementStatus.failed => 'Try again, or move back to This Mac',
  AgentPlacementStatus.outOfCredit => 'Top up to keep going',
  AgentPlacementStatus.notCloudReady || null => null,
};

const _brandWords = {
  'deepseek': 'DeepSeek',
  'openai': 'OpenAI',
  'gpt': 'GPT',
  'mimo': 'MiMo',
  'vl': 'VL',
};

/// A cloud model value that names one of OpenCode's free models.
const _openCodePrefix = 'opencode/';

/// "deepseek-v4.1-flash" reads as "DeepSeek V4.1 Flash".
String _prettyModelName(String name) {
  return name
      .split(RegExp(r'[-_]'))
      .where((word) => word.isNotEmpty)
      .map((word) {
        final lower = word.toLowerCase();
        final brand = _brandWords[lower];
        if (brand != null) return brand;
        if (RegExp(r'^v\d').hasMatch(lower)) return 'V${word.substring(1)}';
        if (RegExp(r'^\d+b$').hasMatch(lower)) return word.toUpperCase();
        return '${word[0].toUpperCase()}${word.substring(1)}';
      })
      .join(' ');
}

/// "opencode/big-pickle" is "Big Pickle"; the trailing "free" is dropped.
String _openCodeModelName(String modelId) => _prettyModelName(
  modelId.substring(_openCodePrefix.length).replaceFirst(RegExp(r'-free$'), ''),
);

/// "deepseek/deepseek-v4.1-flash" reads as "DeepSeek V4.1 Flash";
/// `colony-free` as "Free (OpenCode first)"; "opencode/big-pickle" as
/// "OpenCode · Big Pickle".
String cloudModelLabel(String modelId) {
  if (modelId == 'colony-free') return 'Free (OpenCode first)';
  if (modelId.startsWith(_openCodePrefix)) {
    return 'OpenCode · ${_openCodeModelName(modelId)}';
  }
  return _prettyModelName(modelId.split('/').last);
}

/// What the cloud runs an agent with, e.g. "Colony credits · DeepSeek V4.1
/// Flash", or "Free AI · OpenCode · Big Pickle" for a named OpenCode model.
String? cloudSetupLabel(String? modelId) {
  if (modelId == null) return null;
  if (modelId == 'colony-free') return 'Free AI';
  if (modelId.startsWith(_openCodePrefix)) {
    return 'Free AI · OpenCode · ${_openCodeModelName(modelId)}';
  }
  return 'Colony credits · ${cloudModelLabel(modelId)}';
}

/// The chat header line for an agent, or null when the agent works on a Mac
/// (the header keeps its usual line).
String? agentHeaderStatus(AgentPlacement? placement) {
  if (placement == null || !placement.inCloud) return null;
  return inTheCloudLabel;
}

/// Step chip tail, under the exact words of the plan.
const inTheCloudStep = 'in the cloud';
String moreSteps(int n) => '+$n more';
