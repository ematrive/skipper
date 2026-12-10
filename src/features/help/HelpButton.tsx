import { CircleHelp } from "lucide-react";
import { openHelp } from "../../lib/help";

/** Small "?" that opens the manual at `topic` ("capitolo#sezione"). */
export function HelpButton({ topic, className = "", before, title = "Apri la guida su questo argomento" }: { topic: string; className?: string; before?: () => void; title?: string }) {
  return (
    <button
      type="button"
      className={`shrink-0 rounded-full p-0.5 text-zinc-400 hover:bg-zinc-200 hover:text-sky-600 dark:hover:bg-zinc-800 ${className}`}
      title={title}
      onClick={(e) => {
        e.stopPropagation();
        before?.();
        openHelp(topic);
      }}
    >
      <CircleHelp className="size-4 font-normal" />
    </button>
  );
}
