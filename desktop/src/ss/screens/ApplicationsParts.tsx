import { t } from "@signal-story/i18n";
import { Badge, type BadgeTone } from "@signal-story/ui";
import type { ApplicationSource, Rating } from "./Applications.vm.ts";

// The two small parts the Applications list and one application share: where an application came from, and the chip that
// says how the voice note was rated.

/** "Apply page", "Your invite", or the name of the entrepreneur who brought the person. */
export function sourceText(source: ApplicationSource): string {
  if (source.kind === "apply") return t("p5.applications.source.apply");
  if (source.kind === "invite") return t("p5.applications.source.invite");
  return source.name;
}

const RATING_TONE: Record<Rating, BadgeTone> = {
  strong: "success",
  fair: "attention",
  weak: "danger",
};

/** The rating chip. A voice note that is not scored yet says so, in a neutral chip. */
export function RatingBadge({
  rating,
  inline = false,
}: {
  rating: Rating | null;
  inline?: boolean;
}) {
  return (
    <Badge
      tone={rating === null ? "neutral" : RATING_TONE[rating]}
      inline={inline}
    >
      {t(`p5.applications.rating.${rating ?? "none"}`)}
    </Badge>
  );
}
