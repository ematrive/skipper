import type { ReactNode } from "react";
import { HelpButton } from "../features/help/HelpButton";

export function Modal({
  title,
  onClose,
  children,
  footer,
  wide,
  help,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer: ReactNode;
  wide?: boolean;
  /** Manual topic ("capitolo#sezione"): shows a "?" that closes the dialog and opens the guide. */
  help?: string;
}) {
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/40" onClick={onClose} onKeyDown={(e) => e.key === "Escape" && onClose()}>
      <div
        className={`anim-pop flex max-h-[90vh] ${wide ? "w-[760px]" : "w-[540px]"} flex-col rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900`}
        onClick={(e) => e.stopPropagation()}
      >
        <h2 className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 text-base font-semibold dark:border-zinc-800">
          <span className="min-w-0 flex-1">{title}</span>
          {help && <HelpButton topic={help} before={onClose} title="Apri la guida su questo argomento (chiude la finestra)" />}
        </h2>
        <div className="min-h-0 flex-1 overflow-auto px-5 py-4">{children}</div>
        <div className="flex justify-end gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">{footer}</div>
      </div>
    </div>
  );
}
