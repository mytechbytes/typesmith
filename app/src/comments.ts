export interface Message {
  author: string;
  date: string;
  text: string;
}

export interface Comment extends Message {
  id: number;
  /** The words commented on; equal for a comment on a spot. */
  from: number;
  to: number;
  quote: string;
  replies: Message[];
  resolved: boolean;
}

/** Today, as `2026-01-31`. */
export function today(now = new Date()): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

/** Everyone who wrote a comment, a reply or a change, in order of name. */
export function authors(comments: Comment[], changes: { author: string }[]): string[] {
  const all = [...comments, ...comments.flatMap((c) => c.replies), ...changes].map((m) => m.author);
  return [...new Set(all.filter(Boolean))].sort((a, b) => a.localeCompare(b));
}

/** Whether a thread has something from this author; "" is everyone. */
export const bySomeone = (c: Comment, author: string) => !author || [c, ...c.replies].some((m) => m.author === author);

/**
 * The open comment after or before the one last visited, or else the caret,
 * going round at the ends.
 */
export function nextComment(found: Comment[], active: number | null, at: number, forward: boolean): Comment | undefined {
  const order = found.filter((c) => !c.resolved).sort((a, b) => a.from - b.from || a.id - b.id);
  const step = forward ? 1 : -1;
  const current = order.findIndex((c) => c.id === active);
  if (current >= 0) return order[(current + step + order.length) % order.length];
  if (forward) return order.find((c) => c.from >= at) ?? order[0];
  return order.filter((c) => c.from < at).pop() ?? order[order.length - 1];
}
