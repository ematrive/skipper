/** Views loaded on first use (their code, CodeMirror, xterm… stay out of the startup bundle). */
import { Loader2 } from "lucide-react";
import { lazy, Suspense, type ComponentType } from "react";

/** A component whose module is imported the first time it is shown, with a spinner meanwhile. */
export function lazyView<P extends object>(load: () => Promise<ComponentType<P>>): ComponentType<P> {
  const L = lazy(() => load().then((c) => ({ default: c })));
  const View = (props: P) => (
    <Suspense
      fallback={
        <div className="flex h-full w-full items-center justify-center text-zinc-400">
          <Loader2 className="size-5 animate-spin" />
        </div>
      }
    >
      <L {...props} />
    </Suspense>
  );
  return View;
}
