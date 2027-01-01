import { useEffect, useRef, useState } from "react";

const PAGE = 60;
type Options = IntersectionObserverInit & { /** Like rootMargin, for scrolling areas inside the page. */ scrollMargin?: string };

/** Calls back when the element is near the visible part of its scroll area. */
export function whenNear(el: Element, margin: string, call: () => void) {
  const options: Options = { rootMargin: margin, scrollMargin: margin };
  const io = new IntersectionObserver((e) => e.some((x) => x.isIntersecting) && call(), options);
  io.observe(el);
  return () => io.disconnect();
}

/** A long list, 60 at a time. Put `more` on an element after the last item. `key` starts over when it changes. */
export function usePaged<T>(list: T[], key: string) {
  const [state, setState] = useState({ key, count: PAGE });
  const count = state.key === key ? state.count : PAGE;
  const more = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (more.current) return whenNear(more.current, "800px", () => setState({ key, count: count + PAGE }));
  }, [key, count, list.length]);
  return { items: list.length > count ? list.slice(0, count) : list, more, rest: Math.max(0, list.length - count) };
}
