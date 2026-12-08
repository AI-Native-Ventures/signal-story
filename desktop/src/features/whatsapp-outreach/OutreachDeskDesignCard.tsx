import { UserRound } from "lucide-react";

import { BusinessLogoMark } from "@/features/discovery/BusinessLogoMark";
import { Button } from "@/shared/ui/button";
import { WhatsAppDesignCardActions } from "./WhatsAppDesignBriefDialog";
import type { resolveOutreachContactIdentity } from "./outreachDeskUtils";
import type { WhatsAppContact } from "./whatsappOutreachModels";
import { WHATSAPP_STAGE_LABELS } from "./whatsappOutreachStages";

/**
 * A lead on Needs you for its design: a design to approve, or a design or hosting job that
 * failed. It says what happened in one line and offers the one next step.
 */
export function NeedsDesignCard({
  canApprove,
  canEdit,
  contact,
  designerName,
  identity,
  onOpenChat,
  onRedo,
}: {
  canApprove: boolean;
  canEdit: boolean;
  contact: WhatsAppContact;
  designerName: string | null;
  identity: ReturnType<typeof resolveOutreachContactIdentity>;
  onOpenChat: (waId: string) => void;
  onRedo: (contact: WhatsAppContact) => void;
}) {
  return (
    <article
      className="c3wa-desk-contact-card"
      data-testid={`outreach-needs-contact-${contact.waId}`}
    >
      <div aria-hidden="true" className="c3wa-desk-contact-logo">
        {identity.isLinked ? (
          <BusinessLogoMark
            className="c3wa-desk-logo-mark"
            logoUrl={identity.logoUrl}
            name={identity.displayName}
            placePhotoUrl={identity.placePhotoUrl}
            website={identity.website}
          />
        ) : (
          <UserRound size={20} />
        )}
      </div>
      <div className="c3wa-desk-contact-copy">
        <div className="c3wa-desk-contact-title">
          <h3>{identity.displayName}</h3>
          <span className="is-ready">
            {WHATSAPP_STAGE_LABELS[contact.stage]}
          </span>
        </div>
        <WhatsAppDesignCardActions
          businessName={identity.displayName}
          canApprove={canApprove}
          canEdit={canEdit}
          contact={contact}
          designerName={designerName}
          onRedo={onRedo}
        />
      </div>
      <div className="c3wa-desk-contact-actions">
        <Button
          onClick={() => onOpenChat(contact.waId)}
          size="sm"
          type="button"
          variant="outline"
        >
          Open chat
        </Button>
      </div>
    </article>
  );
}
