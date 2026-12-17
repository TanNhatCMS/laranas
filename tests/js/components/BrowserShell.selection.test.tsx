// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import BrowserShell from '@/components/BrowserShell';
import { browserItemsFor, makeFile, makeFolder } from './shellTestFixtures';
import type { Item } from '@/types/models';

const items: Item[] = [makeFolder(10, 'Docs'), makeFile(1, 'a.txt'), makeFile(2, 'b.txt')];

beforeEach(() => localStorage.clear());
afterEach(cleanup);

function setup(extra: Partial<React.ComponentProps<typeof BrowserShell>> = {}) {
    const onAction = vi.fn();
    const ui = (list: Item[]) => (
        <BrowserShell items={list} browserItems={browserItemsFor(list)} listProps={{}} onAction={onAction} {...extra} />
    );
    const view = render(ui(items));
    return { onAction, rerender: (list: Item[]) => view.rerender(ui(list)) };
}

const check = (name: string) => fireEvent.click(screen.getByLabelText(`Chọn ${name}`));
const key = (k: string, init: KeyboardEventInit = {}) => fireEvent.keyDown(document, { key: k, ...init });
const selected = (id: string) => screen.getByTestId(id).getAttribute('aria-selected') === 'true';

describe('BrowserShell selection (Requirements 18.9, 18.10)', () => {
    it('shows the selected count and permitted toolbar actions', () => {
        setup();
        expect(screen.queryByText(/selected/)).toBeNull();
        check('a.txt');
        expect(screen.getByText('1 selected')).toBeTruthy();
        for (const name of ['Download', 'Rename', 'Delete', 'Share', 'Star']) {
            expect(screen.getByRole('button', { name })).toBeTruthy();
        }
        check('b.txt');
        expect(screen.getByText('2 selected')).toBeTruthy();
        expect(screen.queryByRole('button', { name: 'Rename' })).toBeNull();
    });

    it('Ctrl+A selects everything and Escape clears the Selection', () => {
        setup();
        key('a', { ctrlKey: true });
        expect(screen.getByText('3 selected')).toBeTruthy();
        key('Escape');
        expect(screen.queryByText(/selected/)).toBeNull();
        expect(selected('row-file-1')).toBe(false);
    });

    it('drops keys that leave the visible list', () => {
        const { rerender } = setup();
        key('a', { ctrlKey: true });
        rerender([items[1]]);
        expect(screen.getByText('1 selected')).toBeTruthy();
    });

    it('stores the list or grid choice in localStorage', () => {
        setup();
        fireEvent.click(screen.getByRole('button', { name: 'Bố cục dạng lưới' }));
        expect(localStorage.getItem('laranas.viewMode')).toBe('grid');
        expect(screen.getByTestId('tile-file-1')).toBeTruthy();
    });
});

describe('BrowserShell keyboard shortcuts (Requirements 18.10 to 18.14, 18.16)', () => {
    it('F2 renames only a single selected item', () => {
        const { onAction } = setup();
        check('a.txt');
        key('F2');
        expect(onAction).toHaveBeenCalledWith('rename', ['file:1']);
        onAction.mockClear();
        check('b.txt');
        key('F2');
        expect(onAction).not.toHaveBeenCalled();
    });

    it('Delete asks for confirmation, then runs the action; Cancel runs nothing', () => {
        const { onAction } = setup();
        check('a.txt');
        key('Delete');
        const dialog = screen.getByRole('alertdialog');
        fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
        expect(onAction).not.toHaveBeenCalled();
        key('Delete');
        fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Delete' }));
        expect(onAction).toHaveBeenCalledWith('delete', ['file:1']);
    });

    it('Ctrl+C and Ctrl+X act on the Selection', () => {
        const { onAction } = setup();
        check('a.txt');
        key('c', { ctrlKey: true });
        expect(onAction).toHaveBeenLastCalledWith('copy', ['file:1']);
        key('x', { ctrlKey: true });
        expect(onAction).toHaveBeenLastCalledWith('cut', ['file:1']);
    });

    it('Ctrl+V pastes only when the clipboard has items and the open folder is editable', () => {
        const first = setup();
        key('v', { ctrlKey: true });
        expect(first.onAction).not.toHaveBeenCalled();
        cleanup();
        const second = setup({ clipboardHasItems: true, openFolderEditable: true });
        key('v', { ctrlKey: true });
        expect(second.onAction).toHaveBeenCalledWith('paste', []);
    });

    it('Enter opens a single selected item', () => {
        const { onAction } = setup();
        check('a.txt');
        key('Enter');
        expect(onAction).toHaveBeenCalledWith('open', ['file:1']);
    });

    it('ignores shortcuts while typing in a text field', () => {
        const { onAction } = setup({ children: <input aria-label="search" /> });
        check('a.txt');
        const input = screen.getByLabelText('search');
        input.focus();
        key('Delete');
        key('a', { ctrlKey: true });
        expect(screen.queryByRole('alertdialog')).toBeNull();
        expect(screen.getByText('1 selected')).toBeTruthy();
        expect(onAction).not.toHaveBeenCalled();
    });

    it('ignores shortcuts that need rights the Selection lacks', () => {
        const onAction = vi.fn();
        render(
            <BrowserShell
                items={items}
                browserItems={browserItemsFor(items, ['file:1'])}
                listProps={{}}
                onAction={onAction}
            />,
        );
        check('a.txt');
        key('Delete');
        key('F2');
        key('x', { ctrlKey: true });
        expect(screen.queryByRole('alertdialog')).toBeNull();
        expect(onAction).not.toHaveBeenCalled();
    });
});
