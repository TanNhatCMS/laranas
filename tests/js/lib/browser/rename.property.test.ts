import { describe, it, expect } from 'vite-plus/test';
import * as fc from 'fast-check';
import { validateRename } from '@/lib/browser/rename';

// Feature: laranas-drive-parity, Property 67: Inline rename rejects empty and duplicate names
// **Validates: Requirements 18.12**

const nameArb = fc.string({ minLength: 0, maxLength: 20 });
const nonBlankArb = nameArb.filter((s) => s.trim() !== '');
const blankArb = fc.array(fc.constantFrom(' ', '\t', '\n', '\u00a0'), { maxLength: 6 }).map((a) => a.join(''));

describe('Property 67: inline rename rejects empty and duplicate names', () => {
    it('rejects empty or whitespace-only names', () => {
        return fc.assert(
            fc.property(blankArb, fc.array(nameArb, { maxLength: 8 }), (name, siblings) => {
                const r = validateRename(name, siblings);
                expect(r).toEqual({ ok: false, error: 'empty' });
            }),
            { numRuns: 100 },
        );
    });

    it('rejects a name equal to a sibling name', () => {
        return fc.assert(
            fc.property(
                nonBlankArb,
                fc.array(nameArb, { maxLength: 8 }),
                fc.array(nameArb, { maxLength: 8 }),
                (name, before, after) => {
                    const r = validateRename(name, [...before, name.trim(), ...after]);
                    expect(r).toEqual({ ok: false, error: 'duplicate' });
                },
            ),
            { numRuns: 100 },
        );
    });

    it('accepts every other name, including the item own current name (excluded from siblings)', () => {
        return fc.assert(
            fc.property(nonBlankArb, fc.array(nameArb, { maxLength: 8 }), (name, siblings) => {
                const others = siblings.filter((s) => s !== name.trim());
                const r = validateRename(name, others);
                expect(r).toEqual({ ok: true, name: name.trim() });
            }),
            { numRuns: 100 },
        );
    });
});
