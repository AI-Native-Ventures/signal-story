import { t } from "@signal-story/i18n";
import { type HTMLAttributes, type ReactNode, type Ref, useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";

export type ModalSurfaceProps = {
  /** admin: a centred white card. phone: a sheet that rises from the bottom edge. */
  surface: "admin" | "phone";
  title: string;
  /** Id of the title element, so the dialog can point at it with `aria-labelledby`. */
  titleId?: string;
  /** A small label above the title (admin), for example "Add lead". */
  eyebrow?: string;
  /** The row of actions under the content, right aligned (admin). */
  footer?: ReactNode;
  /** The phone sheet shows a Close control when this is set. */
  onClose?: () => void;
  ref?: Ref<HTMLElement>;
  children: ReactNode;
} & Omit<HTMLAttributes<HTMLElement>, "title" | "children">;

/**
 * The box of a modal and nothing else: no overlay, no focus handling. `Modal` wraps it; the gallery draws it
 * alone to compare with the boards.
 */
export function ModalSurface({
  surface,
  title,
  titleId,
  eyebrow,
  footer,
  onClose,
  ref,
  children,
  ...rest
}: ModalSurfaceProps) {
  return (
    <section ref={ref} className="ss-modal" data-surface={surface} aria-labelledby={titleId} {...rest}>
      {surface === "phone" ? <span className="ss-modal__grabber" aria-hidden="true" /> : null}
      <div className="ss-modal__head">
        {eyebrow !== undefined ? <span className="ss-modal__eyebrow">{eyebrow}</span> : null}
        <h2 id={titleId} className="ss-modal__title">
          {title}
        </h2>
        {surface === "phone" && onClose ? (
          <button type="button" className="ss-modal__close" onClick={onClose}>
            {t("surfaces.modal.close")}
          </button>
        ) : null}
      </div>
      {children}
      {footer !== undefined ? <div className="ss-modal__footer">{footer}</div> : null}
    </section>
  );
}

export type ModalProps = Omit<ModalSurfaceProps, "ref" | "titleId" | "surface"> & {
  open: boolean;
  /** Called on Escape, on a press on the overlay, and on the phone sheet's Close. */
  onClose: () => void;
  surface?: "admin" | "phone";
};

const TABBABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function tabbables(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(TABBABLE)].filter((el) => !el.hasAttribute("inert"));
}

/**
 * A dialog over the page. Focus moves into it on open and returns to the opener on close. Escape and a press on
 * the overlay close it. Everything else on the page is inert (no pointer, no Tab, hidden from screen readers)
 * and Tab cycles inside the dialog.
 */
export function Modal({ open, onClose, surface = "admin", children, ...props }: ModalProps) {
  const titleId = useId();
  const layerRef = useRef<HTMLDivElement | null>(null);
  const dialogRef = useRef<HTMLElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!open) return;
    const layer = layerRef.current;
    const dialog = dialogRef.current;
    if (!layer || !dialog) return;

    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;

    // Make the rest of the page inert. Remember which elements were already inert, and leave them alone on close.
    // `inert` stops pointer and Tab; `aria-hidden` makes older screen readers skip it too.
    const made: { el: HTMLElement; ariaHidden: string | null }[] = [];
    for (const el of document.body.children) {
      if (el === layer || !(el instanceof HTMLElement) || el.inert) continue;
      made.push({ el, ariaHidden: el.getAttribute("aria-hidden") });
      el.inert = true;
      el.setAttribute("aria-hidden", "true");
    }
    const scrollOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";

    (tabbables(dialog)[0] ?? dialog).focus();

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onCloseRef.current();
        return;
      }
      if (event.key !== "Tab") return;
      const items = tabbables(dialog);
      const first = items[0];
      const last = items[items.length - 1];
      if (!first || !last) {
        event.preventDefault();
        dialog.focus();
        return;
      }
      const active = document.activeElement;
      if (!(active instanceof Node) || !dialog.contains(active) || active === dialog) {
        event.preventDefault();
        (event.shiftKey ? last : first).focus();
      } else if (event.shiftKey && active === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onKeyDown);

    return () => {
      document.removeEventListener("keydown", onKeyDown);
      for (const { el, ariaHidden } of made) {
        el.inert = false;
        if (ariaHidden === null) el.removeAttribute("aria-hidden");
        else el.setAttribute("aria-hidden", ariaHidden);
      }
      document.body.style.overflow = scrollOverflow;
      if (opener?.isConnected) opener.focus();
    };
  }, [open]);

  if (!open) return null;
  return createPortal(
    <div
      ref={layerRef}
      className="ss-modal-layer"
      data-surface={surface}
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return;
        // No default: a press on the overlay must not move focus to the body before it goes back to the opener.
        event.preventDefault();
        onClose();
      }}
    >
      <ModalSurface
        {...props}
        ref={dialogRef}
        surface={surface}
        titleId={titleId}
        onClose={onClose}
        role="dialog"
        aria-modal="true"
        tabIndex={-1}
      >
        {children}
      </ModalSurface>
    </div>,
    document.body,
  );
}
