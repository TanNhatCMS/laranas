import { describe, it, expect } from 'vite-plus/test';
import * as fc from 'fast-check';
import {
    contextMenuOn,
    itemKey,
    prune,
    replace,
    selectAll,
    type ItemKey,
    type KeyedItem,
} from '@/lib/browser/selection';

const itemArb: fc.Arbitrary<KeyedItem> = fc.oneof(
    fc.record({ id: fc.integer({ min: 1, max: 50 }), size: fc.nat() }),
    fc.record({ id: fc.integer({ min: 1, max: 50 }) }),
);
const itemsArb = fc.array(itemArb, { maxLength: 30 });
const keyArb: fc.Arbitrary<ItemKey> = fc.oneof(
    fc.integer({ min: 1, max: 50 }).map((n): ItemKey => `file:${n}`),
    fc.integer({ min: 1, max: 50 }).map((n): ItemKey => `folder:${n}`),
);
const selArb = fc.array(keyArb, { maxLength: 20 }).map(replace);

describe('Property 59: selection reducer', () => {
    // Feature: laranas-drive-parity, Property 59: Selection reducer follows its event rules
    it('select-all yields exactly the keys of the open folder items', () => {
        return fc.assert(
            fc.property(itemsArb, (items) => {
                const sel = selectAll(items);
                expect(new Set(sel.keys)).toEqual(new Set(items.map(itemKey)));
                expect(sel.keys.length).toBe(new Set(sel.keys).size);
            }),
            { numRuns: 100 },
        );
    });

    // Feature: laranas-drive-parity, Property 59: Selection reducer follows its event rules
    it('context menu on a selected item leaves selection unchanged; otherwise only that item', () => {
        return fc.assert(
            fc.property(selArb, itemArb, (sel, item) => {
                const key = itemKey(item);
                const out = contextMenuOn(sel, item);
                if (sel.keys.includes(key)) {
                    expect(out).toEqual(sel);
                } else {
                    expect(out.keys).toEqual([key]);
                }
            }),
            { numRuns: 100 },
        );
    });

    // Feature: laranas-drive-parity, Property 59: Selection reducer follows its event rules
    it('prune removes exactly the keys no longer visible', () => {
        return fc.assert(
            fc.property(selArb, fc.array(keyArb, { maxLength: 30 }), (sel, visible) => {
                const vis = new Set(visible);
                const out = prune(sel, visible);
                expect(out.keys).toEqual(sel.keys.filter((k) => vis.has(k)));
                if (out.anchor !== null) expect(vis.has(out.anchor)).toBe(true);
            }),
            { numRuns: 100 },
        );
    });
});
