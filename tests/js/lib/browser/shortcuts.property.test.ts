import { describe, it } from 'vite-plus/test';
import * as fc from 'fast-check';
import { resolveShortcut, type KeyEventLike } from '@/lib/browser/shortcuts';

// Feature: laranas-drive-parity, Property 69: Shortcuts are suppressed while typing
// **Validates: Requirements 18.10, 18.11, 18.12, 18.13, 18.14, 18.18**

const guarded: KeyEventLike[] = [
    { key: 'a', ctrlKey: true },
    { key: 'A', metaKey: true },
    { key: 'Enter' },
    { key: 'F2' },
    { key: 'Delete' },
    { key: 'x', ctrlKey: true },
    { key: 'X', metaKey: true },
    { key: 'c', ctrlKey: true },
    { key: 'C', metaKey: true },
    { key: 'v', ctrlKey: true },
    { key: 'V', metaKey: true },
];

const typingFocus = fc
    .record({
        inTextField: fc.boolean(),
        dialogOpen: fc.boolean(),
        selectionCount: fc.nat(20),
        canRename: fc.boolean(),
        canDelete: fc.boolean(),
        canCut: fc.boolean(),
        clipboardHasItems: fc.boolean(),
        openFolderEditable: fc.boolean(),
        previewOpen: fc.boolean(),
        menuOpen: fc.boolean(),
    })
    .filter((f) => f.inTextField || f.dialogOpen);

describe('Property 69: Shortcuts are suppressed while typing', () => {
    it('returns no command for guarded keys in text fields or dialogs', () => {
        return fc.assert(
            fc.property(fc.constantFrom(...guarded), typingFocus, (event, focus) => {
                return resolveShortcut(event, focus) === null;
            }),
            { numRuns: 200 },
        );
    });

    it('maps documented keys to documented commands on the list', () => {
        const listFocus = fc.record({
            selectionCount: fc.integer({ min: 1, max: 20 }),
            canRename: fc.constant(true),
            canDelete: fc.constant(true),
            canCut: fc.constant(true),
            clipboardHasItems: fc.constant(true),
            openFolderEditable: fc.constant(true),
            inTextField: fc.constant(false),
            dialogOpen: fc.constant(false),
        });
        const mod = fc.constantFrom<'ctrlKey' | 'metaKey'>('ctrlKey', 'metaKey');
        const upper = fc.boolean();
        return fc.assert(
            fc.property(listFocus, mod, upper, (focus, m, up) => {
                const k = (c: string): KeyEventLike => ({ key: up ? c.toUpperCase() : c, [m]: true });
                const single = { ...focus, selectionCount: 1 };
                return (
                    resolveShortcut(k('a'), focus) === 'select-all' &&
                    resolveShortcut(k('c'), focus) === 'copy' &&
                    resolveShortcut(k('x'), focus) === 'cut' &&
                    resolveShortcut(k('v'), focus) === 'paste' &&
                    resolveShortcut({ key: 'Enter' }, single) === 'open' &&
                    resolveShortcut({ key: 'F2' }, single) === 'rename' &&
                    resolveShortcut({ key: 'Delete' }, focus) === 'delete'
                );
            }),
            { numRuns: 200 },
        );
    });
});
