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

type OpenModal = { layer: HTMLElement; dialog: HTMLElement; close: () => void };

/** Every open modal, bottom first. Only the last one is on top: it alone gets Escape, Tab and the pointer. */
const stack: OpenModal[] = [];

/** What the page looked like before the first modal opened. Set on the first push, undone on the last pop. */
let pageLock: { made: { el: HTMLElement; ariaHidden: string | null }[]; overflow: string } | null = null;

function trapTab(dialog: HTMLElement, event: KeyboardEvent) {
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
}

/** One listener for all modals. It talks to the top one only. */
function onKeyDown(event: KeyboardEvent) {
  const top = stack[stack.length - 1];
  if (!top) return;
  if (event.key === "Escape") {
    event.preventDefault();
    top.close();
  } else if (event.key === "Tab") {
    trapTab(top.dialog, event);
  }
}

/** The top layer takes part in the page; every layer under it is inert, as the rest of the page is. */
function syncLayers() {
  stack.forEach((entry, index) => {
    const isTop = index === stack.length - 1;
    entry.layer.inert = !isTop;
    if (isTop) entry.layer.removeAttribute("aria-hidden");
    else entry.layer.setAttribute("aria-hidden", "true");
  });
}

function lockPage() {
  // Remember which elements were already inert, and leave them alone on close.
  // `inert` stops pointer and Tab; `aria-hidden` makes older screen readers skip it too.
  const made: { el: HTMLElement; ariaHidden: string | null }[] = [];
  for (const el of document.body.children) {
    if (!(el instanceof HTMLElement) || el.inert || el.classList.contains("ss-modal-layer")) continue;
    made.push({ el, ariaHidden: el.getAttribute("aria-hidden") });
    el.inert = true;
    el.setAttribute("aria-hidden", "true");
  }
  pageLock = { made, overflow: document.body.style.overflow };
  document.body.style.overflow = "hidden";
  document.addEventListener("keydown", onKeyDown);
}

function unlockPage() {
  if (!pageLock) return;
  document.removeEventListener("keydown", onKeyDown);
  for (const { el, ariaHidden } of pageLock.made) {
    el.inert = false;
    if (ariaHidden === null) el.removeAttribute("aria-hidden");
    else el.setAttribute("aria-hidden", ariaHidden);
  }
  document.body.style.overflow = pageLock.overflow;
  pageLock = null;
}

/** Returns the undo. Closing out of order is safe: the page unlocks when the last modal leaves, not before. */
function pushModal(entry: OpenModal): () => void {
  stack.push(entry);
  if (!pageLock) lockPage();
  syncLayers();
  return () => {
    const index = stack.indexOf(entry);
    if (index === -1) return;
    stack.splice(index, 1);
    if (stack.length === 0) unlockPage();
    else syncLayers();
  };
}

/**
 * The behaviour of a modal layer, for any overlay that must act like a modal (the dialog, the coach mark): focus
 * moves into `dialogRef` on open and returns to the opener on close, Escape calls `onClose`, Tab cycles inside the
 * dialog, and the rest of the page is inert while the layer is open. Attach `layerRef` to the overlay (it must carry
 * the `ss-modal-layer` class, so the page lock leaves it alone) and `dialogRef` to the box inside it.
 */
export function useModalLayer(open: boolean, onClose: () => void) {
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
    const entry: OpenModal = { layer, dialog, close: () => onCloseRef.current() };
    const pop = pushModal(entry);
    (tabbables(dialog)[0] ?? dialog).focus();

    return () => {
      pop();
      // The opener of a lower modal is under the top one's inert page, so closing it first cannot pull focus away.
      if (opener?.isConnected) opener.focus();
    };
  }, [open]);

  return { layerRef, dialogRef };
}

/**
 * A dialog over the page. Focus moves into it on open and returns to the opener on close. Escape and a press on
 * the overlay close it. Everything else on the page is inert (no pointer, no Tab, hidden from screen readers)
 * and Tab cycles inside the dialog. Modals can stack: Escape and Tab go to the one on top, and the page stays
 * locked until the last one is gone, in whatever order they close.
 */
export function Modal({ open, onClose, surface = "admin", children, ...props }: ModalProps) {
  const titleId = useId();
  const { layerRef, dialogRef } = useModalLayer(open, onClose);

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
