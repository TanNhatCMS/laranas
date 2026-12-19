import * as fc from 'fast-check';
import { describe, expect, it } from 'vite-plus/test';
import { segmentComment } from '@/lib/browser/mentions';

// Feature: laranas-drive-parity, Property 74: Mention segmentation round trip
// **Validates: Requirements 12.9**
describe('mentions property', () => {
    const body = fc
        .array(
            fc.oneof(
                fc.string({ maxLength: 12 }),
                fc.stringMatching(/^@[A-Za-z0-9_]{1,8}([.-][A-Za-z0-9_]{1,4})?$/),
                fc.constantFrom('@', ' ', '\n', 'a@b', '@@x', '@x.', '@é'),
            ),
            { maxLength: 10 },
        )
        .map((parts) => parts.join(''));

    it('Property 74: segments concatenate to the body and mentions are exactly the @username tokens', () => {
        return fc.assert(
            fc.property(body, (b) => {
                const segs = segmentComment(b);
                expect(segs.map((s) => s.text).join('')).toBe(b);
                const expected = [...b.matchAll(/@[A-Za-z0-9_]+(?:[.-][A-Za-z0-9_]+)*/g)].map((m) => m[0]);
                const mentions = segs.filter((s) => s.kind === 'mention');
                expect(mentions.map((s) => s.text)).toEqual(expected);
                for (const m of mentions) {
                    expect(m.text.startsWith('@')).toBe(true);
                    expect((m as { username: string }).username).toBe(m.text.slice(1));
                }
                for (const s of segs) if (s.kind === 'text') expect(s.text.length).toBeGreaterThan(0);
            }),
            { numRuns: 200 },
        );
    });
});
