/** The icon of a «Pagina web»: the site's favicon when known, else a globe. */
import { useState } from "react";
import { Globe } from "lucide-react";

export function WebIcon({ icon, className = "size-3.5" }: { icon?: string | null; className?: string }) {
  const [broken, setBroken] = useState<string | null>(null);
  if (!icon || broken === icon) return <Globe className={`${className} shrink-0 opacity-70`} />;
  return <img src={icon} alt="" draggable={false} className={`${className} shrink-0 rounded-sm object-contain`} onError={() => setBroken(icon)} />;
}
