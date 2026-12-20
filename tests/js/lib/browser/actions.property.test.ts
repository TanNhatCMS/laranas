import { describe, expect, it } from 'vite-plus/test';
import * as fc from 'fast-check';
import { availableActions, canDownload } from '@/lib/browser/actions';
import type { BrowserAction, BrowserItem } from '@/lib/browser/types-actions';

const permissionsArb = fc.record({
    canView: fc.option(fc.boolean(), { nil: undefined }),
    canEdit: fc.boolean(),
    canDownload: fc.boolean(),
    canShare: fc.option(fc.boolean(), { nil: undefined }),
    readOnly: fc.option(fc.boolean(), { nil: undefined }),
    blockDownload: fc.option(fc.boolean(), { nil: undefined }),
});

const itemArb = (i: number): fc.Arbitrary<BrowserItem> =>
    fc
        .record({
            kind: fc.constantFrom('folder' as const, 'file' as const),
            permissions: permissionsArb,
        })
        .map(({ kind, permissions }) => ({
            key: `${kind}:${i}`,
            id: i,
            kind,
            name: `n${i}`,
            permissions,
        }));

const selectionArb = fc
    .integer({ min: 0, max: 6 })
    .chain((n) => fc.tuple(...Array.from({ length: n }, (_, i) => itemArb(i))));

const contextArb = fc.record({
    clipboardHasItems: fc.boolean(),
    openFolderEditable: fc.boolean(),
});

/** Independent oracle: is `action` permitted for this single item? */
function permitted(item: BrowserItem, action: BrowserAction): boolean {
    const p = item.permissions;
    switch (action) {
        case 'download':
            return canDownload(p);
        case 'share':
            return p.canShare === true;
        case 'rename':
        case 'move':
        case 'cut':
        case 'delete':
            return p.canEdit && !p.readOnly;
        case 'preview':
            return p.canView !== false && item.kind === 'file';
        case 'paste':
            return true;
        default:
            return p.canView !== false;
    }
}

describe('actions property tests', () => {
    // Feature: laranas-drive-parity, Property 60: Offered actions never exceed permitted actions
    // **Validates: Requirements 14.11, 18.6, 18.7, 18.22**
    it('offered actions never exceed permitted actions', () => {
        return fc.assert(
            fc.property(selectionArb, contextArb, (selection, context) => {
                const actions = availableActions(selection, context);
                for (const action of actions) {
                    if (action === 'paste') continue;
                    for (const item of selection) {
                        expect(permitted(item, action)).toBe(true);
                    }
                }
                if (selection.length !== 1) expect(actions).not.toContain('rename');
                if (selection.some((i) => i.permissions.readOnly)) {
                    for (const a of ['rename', 'move', 'cut', 'delete'] as const) {
                        expect(actions).not.toContain(a);
                    }
                }
                if (selection.some((i) => i.permissions.blockDownload)) {
                    expect(actions).not.toContain('download');
                }
            }),
            { numRuns: 200 },
        );
    });
});
