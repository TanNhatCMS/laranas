import type { CommentSegment } from './types-admission';

const MENTION = /@[A-Za-z0-9_]+(?:[.-][A-Za-z0-9_]+)*/g;

/** Split a comment body into text and `@username` segments; they concatenate back to the body. */
export function segmentComment(body: string): CommentSegment[] {
    const segments: CommentSegment[] = [];
    let last = 0;
    for (const m of body.matchAll(MENTION)) {
        const start = m.index ?? 0;
        if (start > last) segments.push({ kind: 'text', text: body.slice(last, start) });
        segments.push({ kind: 'mention', text: m[0], username: m[0].slice(1) });
        last = start + m[0].length;
    }
    if (last < body.length) segments.push({ kind: 'text', text: body.slice(last) });
    return segments;
}
