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
