// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import BrowserShell from '@/components/BrowserShell';
import { browserItemsFor, makeDataTransfer, makeFile, makeFolder } from './shellTestFixtures';
import type { ItemKey } from '@/lib/browser/selection';
import type { Item } from '@/types/models';

beforeEach(() => localStorage.clear());
afterEach(cleanup);

const docs = makeFolder(10, 'Docs');
const sub = makeFolder(11, 'Sub', { folder_id: 10 });
const locked = makeFolder(12, 'Locked');
const file = makeFile(1, 'a.txt');
const items: Item[] = [docs, sub, locked, file];

function setup(ancestry: Record<number, string[]> = {}) {
    const onDropItems = vi.fn();
    const onDropRejected = vi.fn();
    render(
        <BrowserShell
            items={items}
            browserItems={browserItemsFor(items, ['folder:12' as ItemKey])}
            onAction={vi.fn()}
            onDropItems={onDropItems}
            listProps={{ onDropRejected, getAncestry: (f) => ancestry[f.id] ?? [] }}
        />,
    );
    return { onDropItems, onDropRejected };
}

function drag(from: string, to: string) {
    const dt = makeDataTransfer();
    fireEvent.dragStart(screen.getByTestId(from), { dataTransfer: dt });
    fireEvent.dragOver(screen.getByTestId(to), { dataTransfer: dt });
    fireEvent.drop(screen.getByTestId(to), { dataTransfer: dt });
}

describe('BrowserShell drag and drop (Requirements 18.15, 18.19)', () => {
    it('moves a dragged file into an editable folder', () => {
        const { onDropItems, onDropRejected } = setup();
        drag('row-file-1', 'row-folder-10');
        expect(onDropItems).toHaveBeenCalledWith(['file:1'], { folderId: 10 });
        expect(onDropRejected).not.toHaveBeenCalled();
    });

    it('highlights a folder while a dragged item is over it', () => {
        setup();
        const dt = makeDataTransfer();
        fireEvent.dragStart(screen.getByTestId('row-file-1'), { dataTransfer: dt });
        fireEvent.dragOver(screen.getByTestId('row-folder-10'), { dataTransfer: dt });
        expect(screen.getByTestId('row-folder-10').className).toContain('ring-2');
        fireEvent.dragLeave(screen.getByTestId('row-folder-10'), { dataTransfer: dt });
        expect(screen.getByTestId('row-folder-10').className).not.toContain('ring-2');
    });

    it('rejects dropping a folder on itself with feedback', () => {
        const { onDropItems, onDropRejected } = setup();
        drag('row-folder-10', 'row-folder-10');
        expect(onDropItems).not.toHaveBeenCalled();
        expect(onDropRejected).toHaveBeenCalledWith('target-is-dragged', docs);
    });

    it('rejects dropping a folder into its own descendant with feedback', () => {
        const { onDropItems, onDropRejected } = setup({ 11: ['folder:10'] });
        drag('row-folder-10', 'row-folder-11');
        expect(onDropItems).not.toHaveBeenCalled();
        expect(onDropRejected).toHaveBeenCalledWith('target-in-dragged-folder', sub);
    });

    it('rejects a drop onto a folder the user cannot edit with feedback', () => {
        const { onDropItems, onDropRejected } = setup();
        drag('row-file-1', 'row-folder-12');
        expect(onDropItems).not.toHaveBeenCalled();
        expect(onDropRejected).toHaveBeenCalledWith('no-edit-rights', locked);
    });

    it('does not make read-only items draggable', () => {
        setup();
        expect(screen.getByTestId('row-folder-12').getAttribute('draggable')).toBe('false');
        expect(screen.getByTestId('row-file-1').getAttribute('draggable')).toBe('true');
    });

    it('does not make a drop target out of file rows', () => {
        const { onDropItems, onDropRejected } = setup();
        drag('row-folder-10', 'row-file-1');
        expect(onDropItems).not.toHaveBeenCalled();
        expect(onDropRejected).not.toHaveBeenCalled();
    });
});
