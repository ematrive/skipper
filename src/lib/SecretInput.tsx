import { Eye, EyeOff } from "lucide-react";
import { useState, type ComponentProps } from "react";

/** A password field with the eye that shows what was typed (hidden again when remounted). */
export function SecretInput({ className = "", ...props }: Omit<ComponentProps<"input">, "type">) {
  const [show, setShow] = useState(false);
  return (
    <div className="relative">
      <input {...props} type={show ? "text" : "password"} autoComplete={props.autoComplete ?? "off"} className={`${className} pr-9`} />
      <button
        type="button"
        tabIndex={-1}
        className="absolute inset-y-0 right-0 flex w-9 items-center justify-center text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"
        title={show ? "Nascondi la password" : "Mostra la password"}
        aria-label={show ? "Nascondi la password" : "Mostra la password"}
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => setShow(!show)}
      >
        {show ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
      </button>
    </div>
  );
}
